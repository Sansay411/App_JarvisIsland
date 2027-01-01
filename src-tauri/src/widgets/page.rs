//! The page of a widget as it is given to its frame.
//!
//! The address matters. Tauri takes `http://<scheme>.localhost` for the app's
//! own and would let a page there call any command; `<scheme>.box.localhost` is
//! answered by the same handler but counts as a foreign site, so the page has
//! no commands even if it finds its way out of the sandbox.

use serde_json::Value;
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{AppHandle, Manager};

use super::{Widget, Widgets};

pub const SCHEME: &str = "jwidget";

#[cfg(any(windows, target_os = "android"))]
pub const ORIGIN: &str = "http://jwidget.box.localhost";
#[cfg(not(any(windows, target_os = "android")))]
pub const ORIGIN: &str = "jwidget://box.localhost";

/// What the page may reach: its own inline code, pictures inside it and, when
/// the user has said so, the hosts it has asked for.
pub fn policy(w: &Widget) -> String {
    let hosts = if w.net {
        w.hosts
            .iter()
            .map(|h| format!(" https://{h}"))
            .collect::<String>()
    } else {
        String::new()
    };
    let connect = if hosts.is_empty() { " 'none'" } else { &hosts };
    format!(
        "sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline'; \
         style-src 'unsafe-inline'; font-src data: {ORIGIN}; img-src data: blob:{hosts}; \
         media-src data: blob:{hosts}; connect-src{connect}; frame-src 'none'; \
         child-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; \
         webrtc 'block'"
    )
}

const STYLE: &str = r#"
@font-face{font-family:Onest;src:url(ORIGIN/font/latin) format("woff2");font-weight:100 900;unicode-range:U+0000-00FF,U+2000-206F,U+20AC,U+2190-2193,U+2212}
@font-face{font-family:Onest;src:url(ORIGIN/font/cyrillic) format("woff2");font-weight:100 900;unicode-range:U+0301,U+0400-045F,U+0490-0491,U+04B0-04B1,U+2116}
:root{color-scheme:dark;--text:#f4f4f6;--dim:DIM;--line:rgba(255,255,255,.12);--accent:ACCENT}
*,*::before,*::after{box-sizing:border-box}
html,body{margin:0;height:100%;overflow:hidden;background:transparent}
body{color:var(--text);font:500 13px/1.35 Onest,"Segoe UI Variable Text","Segoe UI",system-ui,sans-serif;-webkit-font-smoothing:antialiased;user-select:none;cursor:default}
button,input,textarea{font:inherit;color:inherit}
::-webkit-scrollbar{width:0;height:0}
@media (prefers-reduced-motion:reduce){*{animation:none!important;transition:none!important}}
"#;

/// The page speaks to its frame only through these messages.
const SCRIPT: &str = r#"(()=>{
const up=(m)=>parent.postMessage({jarvis:m},"*");
const bad=(t)=>up({type:"error",text:String(t||"ошибка").slice(0,300)});
addEventListener("error",(e)=>bad(e.message||("не загрузилось: "+((e.target&&(e.target.src||e.target.href))||""))),true);
addEventListener("unhandledrejection",(e)=>bad((e.reason&&e.reason.message)||e.reason));
addEventListener("securitypolicyviolation",(e)=>bad("закрыто правилами виджета: "+(e.blockedURI||e.violatedDirective)));
addEventListener("load",()=>setTimeout(()=>up({type:"ready"}),30));
addEventListener("pointerdown",(e)=>{
 if(e.button!==0||!(e.target instanceof Element))return;
 if(e.target.closest("button,a,input,textarea,select,label,canvas,[contenteditable],[data-no-drag]"))return;
 if(getComputedStyle(e.target).cursor==="pointer")return;
 up({type:"drag"});
});
addEventListener("contextmenu",(e)=>{e.preventDefault();up({type:"menu"})});
Object.defineProperty(window,"jarvis",{value:Object.freeze({data:DATA,online:ONLINE,save:(v)=>up({type:"save",data:JSON.parse(JSON.stringify(v===undefined?null:v))})})});
})();"#;

pub fn accent(color: &str) -> &'static str {
    match color {
        "violet" => "#c4b0ff",
        "coral" => "#ffab9b",
        "sun" => "#ffd666",
        "mint" => "#8fe8bd",
        "sky" => "#a6dcff",
        _ => "#6cc7ff",
    }
}

/// Small words on a coloured card need more light than on a dark one.
fn dim(color: &str) -> &'static str {
    match color {
        "graphite" | "black" | "clear" => "#a2a2aa",
        _ => "rgba(255,255,255,.78)",
    }
}

/// JSON inside a `<script>`: nothing in it may close the tag.
fn in_script(v: &Value) -> String {
    v.to_string()
        .replace('<', "\\u003c")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

pub fn document(w: &Widget, html: &str, data: &Value) -> String {
    let style = STYLE
        .replace("ORIGIN", ORIGIN)
        .replace("DIM", dim(&w.color))
        .replace("ACCENT", accent(&w.color));
    // The data goes in last: words of the user must not be taken for a mark.
    let script = SCRIPT
        .replace("ONLINE", if w.net { "true" } else { "false" })
        .replace("DATA", &in_script(data));
    format!(
        "<!doctype html><meta charset=\"utf-8\"><style>{style}</style><script>{script}</script>\n{html}"
    )
}

fn font(app: &AppHandle, name: &str) -> Option<Vec<u8>> {
    let part = match name {
        "latin" => "onest-latin-wght",
        "cyrillic" => "onest-cyrillic-wght",
        _ => return None,
    };
    let assets = app.asset_resolver();
    let path = assets
        .iter()
        .map(|(p, _)| p.to_string())
        .find(|p| p.contains(part) && p.ends_with(".woff2"))?;
    Some(assets.get(path)?.bytes)
}

fn answer(status: StatusCode, kind: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, kind)
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::REFERRER_POLICY, "no-referrer")
        .body(body)
        .unwrap_or_default()
}

pub fn serve(app: &AppHandle, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let path = request.uri().path().trim_matches('/').to_string();
    let missing = || answer(StatusCode::NOT_FOUND, "text/plain", Vec::new());
    if let Some(name) = path.strip_prefix("font/") {
        let Some(bytes) = font(app, name) else {
            return missing();
        };
        let mut r = answer(StatusCode::OK, "font/woff2", bytes);
        // The frame has no origin of its own, fonts need this to load there.
        r.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            header::HeaderValue::from_static("*"),
        );
        return r;
    }
    let Some(all) = app.try_state::<Widgets>() else {
        return missing();
    };
    let Ok(w) = all.get(&path) else {
        return missing();
    };
    let Ok(html) = all.page(&w.id) else {
        return missing();
    };
    let body = document(&w, &html, &all.data(&w.id));
    let mut r = answer(StatusCode::OK, "text/html; charset=utf-8", body.into());
    if let Ok(v) = header::HeaderValue::from_str(&policy(&w)) {
        r.headers_mut().insert(header::CONTENT_SECURITY_POLICY, v);
        r
    } else {
        // Never a page without its policy.
        missing()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn widget(net: bool, hosts: &[&str]) -> Widget {
        serde_json::from_value(json!({
            "id": "a", "kind": "html", "title": "A", "place": "window", "size": "m",
            "hosts": hosts, "net": net,
        }))
        .unwrap()
    }

    #[test]
    fn nothing_goes_out_until_the_user_allows_it() {
        let closed = policy(&widget(false, &["api.example.com"]));
        assert!(closed.contains("connect-src 'none'"));
        assert!(!closed.contains("example.com"));
        let open = policy(&widget(true, &["api.example.com"]));
        assert!(open.contains("connect-src https://api.example.com;"));
        assert!(open.starts_with("sandbox allow-scripts;"));
        // No way to the app: same-origin would hand the page its storage.
        assert!(!open.contains("allow-same-origin") && !open.contains("ipc"));
    }

    #[test]
    fn the_address_is_foreign_to_the_app() {
        // `is_local_url` of Tauri: a host `<registered scheme>.localhost`.
        if cfg!(windows) {
            let host = ORIGIN.strip_prefix("http://").unwrap();
            assert_ne!(host.strip_suffix(".localhost"), Some(SCHEME));
            assert!(host.starts_with(&format!("{SCHEME}.")));
        }
    }

    #[test]
    fn saved_words_cannot_break_out_of_the_script() {
        let d = document(
            &widget(false, &[]),
            "<b>hi</b>",
            &json!({"t": "</script><script>alert(1)</script> ONLINE"}),
        );
        assert_eq!(d.matches("</script>").count(), 1);
        assert!(d.contains("ONLINE\"}"), "the user's words stay as they are");
        assert!(d.ends_with("<b>hi</b>"));
        assert!(d.contains("online:false"));
    }
}
