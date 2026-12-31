use crate::apps::AppEntry;

#[derive(Debug, Clone)]
pub struct OpenWindow {
    pub xid: u32,
    pub wm_class: Vec<String>,
}

/// Finds an open window that matches `app` (by `StartupWMClass`, binary name, or desktop ID).
pub fn find_matching_window(windows: &[OpenWindow], app: &AppEntry) -> Option<u32> {
    if windows.is_empty() {
        return None;
    }

    // 1. Exact match on StartupWMClass (Freedesktop standard)
    if let Some(swm) = &app.startup_wm_class {
        let target = swm.to_lowercase();
        if let Some(w) = windows
            .iter()
            .find(|w| w.wm_class.iter().any(|c| c == &target))
        {
            return Some(w.xid);
        }
    }

    // 2. Exact match on bin_name, desktop id, or last dot segment of desktop id
    let mut candidates = Vec::new();
    let bin_lower = app.bin_name.to_lowercase();
    if !bin_lower.is_empty() {
        candidates.push(bin_lower);
    }
    let id_lower = app.id.to_lowercase();
    if !id_lower.is_empty() {
        candidates.push(id_lower.clone());
        if let Some(last) = id_lower.rsplit('.').next()
            && last.len() >= 3
        {
            candidates.push(last.to_string());
        }
    }

    for cand in &candidates {
        if let Some(w) = windows
            .iter()
            .find(|w| w.wm_class.iter().any(|c| c == cand))
        {
            return Some(w.xid);
        }
    }

    // 3. Relaxed prefix match for wrapper binaries (e.g. google-chrome-stable <-> google-chrome,
    //    gnome-terminal <-> gnome-terminal-server)
    for cand in &candidates {
        let norm_cand = normalize_token(cand);
        if norm_cand.len() < 4 {
            continue;
        }
        if let Some(w) = windows.iter().find(|w| {
            w.wm_class.iter().any(|c| {
                let norm_c = normalize_token(c);
                norm_c.len() >= 4
                    && (norm_c.starts_with(&norm_cand) || norm_cand.starts_with(&norm_c))
            })
        }) {
            return Some(w.xid);
        }
    }

    None
}

fn normalize_token(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

#[cfg(target_os = "linux")]
pub fn list_open_windows() -> Vec<OpenWindow> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};

    let Ok((conn, screen_num)) = x11rb::connect(None) else {
        return Vec::new();
    };
    let Some(screen) = conn.setup().roots.get(screen_num) else {
        return Vec::new();
    };
    let root = screen.root;

    // Pipeline atom lookups in one round-trip (Switchblade `os_linux_wm.c:475-486`):
    // prefer `_NET_CLIENT_LIST_STACKING` walked top-to-bottom so the most recently
    // active window of an app is focused first, and skip dock/desktop windows.
    let c_stack = conn.intern_atom(false, b"_NET_CLIENT_LIST_STACKING").ok();
    let c_list = conn.intern_atom(false, b"_NET_CLIENT_LIST").ok();
    let c_type = conn.intern_atom(false, b"_NET_WM_WINDOW_TYPE").ok();
    let c_dock = conn.intern_atom(false, b"_NET_WM_WINDOW_TYPE_DOCK").ok();
    let c_desktop = conn.intern_atom(false, b"_NET_WM_WINDOW_TYPE_DESKTOP").ok();

    let a_stack = c_stack.and_then(|c| c.reply().ok()).map(|r| r.atom);
    let a_list = c_list.and_then(|c| c.reply().ok()).map(|r| r.atom);
    let a_type = c_type.and_then(|c| c.reply().ok()).map(|r| r.atom);
    let a_dock = c_dock.and_then(|c| c.reply().ok()).map(|r| r.atom);
    let a_desktop = c_desktop.and_then(|c| c.reply().ok()).map(|r| r.atom);

    let mut client_ids: Vec<u32> = Vec::new();
    if let Some(atom) = a_stack
        && let Ok(cookie) = conn.get_property(false, root, atom, AtomEnum::WINDOW, 0, u32::MAX)
        && let Ok(reply) = cookie.reply()
        && let Some(vals) = reply.value32()
    {
        client_ids = vals.collect();
        // Stacking order is bottom-to-top; reverse so most recent/top window comes first.
        client_ids.reverse();
    }
    if client_ids.is_empty()
        && let Some(atom) = a_list
        && let Ok(cookie) = conn.get_property(false, root, atom, AtomEnum::WINDOW, 0, u32::MAX)
        && let Ok(reply) = cookie.reply()
        && let Some(vals) = reply.value32()
    {
        client_ids = vals.collect();
    }
    if client_ids.is_empty() {
        return Vec::new();
    }

    // Pipeline WM_CLASS and _NET_WM_WINDOW_TYPE requests in a single X11 round-trip.
    let cookies: Vec<_> = client_ids
        .into_iter()
        .filter_map(|xid| {
            let cls = conn
                .get_property(false, xid, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 1024)
                .ok()?;
            let wtype = a_type.and_then(|atom| {
                conn.get_property(false, xid, atom, AtomEnum::ATOM, 0, 16)
                    .ok()
            });
            Some((xid, cls, wtype))
        })
        .collect();

    let mut result = Vec::with_capacity(cookies.len());
    for (xid, cls_cookie, type_cookie) in cookies {
        if let Some(tc) = type_cookie
            && let Ok(tr) = tc.reply()
            && let Some(mut types) = tr.value32()
            && types.any(|t| Some(t) == a_dock || Some(t) == a_desktop)
        {
            continue;
        }

        let Ok(cls_reply) = cls_cookie.reply() else {
            continue;
        };
        let wm_class: Vec<String> = cls_reply
            .value
            .split(|&b| b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        if wm_class.is_empty()
            || wm_class
                .iter()
                .any(|c| c == "flint" || c == "io.github.wheelshed.flint")
        {
            continue;
        }

        result.push(OpenWindow { xid, wm_class });
    }
    result
}

#[cfg(not(target_os = "linux"))]
pub fn list_open_windows() -> Vec<OpenWindow> {
    Vec::new()
}

#[cfg(target_os = "linux")]
pub fn activate_window(xid: u32) -> bool {
    use x11rb::CURRENT_TIME;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt, EventMask};

    let Ok((conn, screen_num)) = x11rb::connect(None) else {
        return false;
    };
    let Some(screen) = conn.setup().roots.get(screen_num) else {
        return false;
    };
    let root = screen.root;

    let intern = |name: &[u8]| -> Option<u32> {
        conn.intern_atom(false, name)
            .ok()?
            .reply()
            .ok()
            .map(|r| r.atom)
    };

    let Some(net_active) = intern(b"_NET_ACTIVE_WINDOW") else {
        return false;
    };

    // Switch virtual desktop first if the target window lives on another workspace.
    if let (Some(wm_desktop), Some(cur_desktop)) =
        (intern(b"_NET_WM_DESKTOP"), intern(b"_NET_CURRENT_DESKTOP"))
    {
        let target_desk = conn
            .get_property(false, xid, wm_desktop, AtomEnum::CARDINAL, 0, 1)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32()?.next());
        let current_desk = conn
            .get_property(false, root, cur_desktop, AtomEnum::CARDINAL, 0, 1)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32()?.next());

        if let (Some(td), Some(cd)) = (target_desk, current_desk)
            && td != u32::MAX
            && td != cd
        {
            let switch_ev =
                ClientMessageEvent::new(32, root, cur_desktop, [td, CURRENT_TIME, 0, 0, 0]);
            let _ = conn.send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                switch_ev,
            );
        }
    }

    // Source indication = 2 (pager/launcher) asks the WM to unminimize & focus immediately.
    let active_ev = ClientMessageEvent::new(32, xid, net_active, [2, CURRENT_TIME, 0, 0, 0]);
    let sent = conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        active_ev,
    );
    let ok = sent.is_ok() && conn.flush().is_ok();
    if ok {
        // Round-trip sync so the X server processes the ClientMessage before the socket drops.
        let _ = conn.get_input_focus().ok().and_then(|c| c.reply().ok());
    }
    ok
}

#[cfg(not(target_os = "linux"))]
pub fn activate_window(_xid: u32) -> bool {
    false
}
