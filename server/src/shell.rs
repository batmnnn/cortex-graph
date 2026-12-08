//! Native Cortex window. The interface is the same local UI, drawn in the app
//! instead of handed off to a browser.

use anyhow::anyhow;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    platform::macos::{ActivationPolicy, EventLoopExtMacOS},
    platform::run_return::EventLoopExtRunReturn,
    window::{Theme, WindowBuilder},
};
use wry::WebViewBuilder;

pub fn run(url: &str) -> anyhow::Result<()> {
    let mut event_loop = EventLoop::new();
    event_loop.set_activation_policy(ActivationPolicy::Regular);

    let window = WindowBuilder::new()
        .with_title("Cortex")
        .with_inner_size(LogicalSize::new(1180.0, 780.0))
        .with_min_inner_size(LogicalSize::new(900.0, 620.0))
        .with_theme(Some(Theme::Dark))
        .build(&event_loop)
        .map_err(|err| anyhow!("could not open the Cortex window: {err}"))?;

    let origin = app_origin(url);
    let webview = WebViewBuilder::new()
        .with_url(url)
        .with_background_color((28, 28, 31, 255))
        .with_accept_first_mouse(true)
        .with_navigation_handler({
            let origin = origin.clone();
            move |next| keep_in_app(&origin, &next)
        })
        .with_new_window_req_handler({
            let origin = origin.clone();
            move |next, _features| {
                if keep_in_app(&origin, &next) {
                    wry::NewWindowResponse::Allow
                } else {
                    wry::NewWindowResponse::Deny
                }
            }
        })
        .build(&window)
        .map_err(|err| anyhow!("could not open the Cortex window: {err}"))?;

    event_loop.run_return(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        let _keep_webview = &webview;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
    });
    Ok(())
}

fn app_origin(url: &str) -> String {
    url.trim_end_matches('/').to_string()
}

/// Pages inside Cortex stay in the window. Reading links open in the browser.
fn keep_in_app(origin: &str, url: &str) -> bool {
    if url.is_empty() || url == "about:blank" || url.starts_with(origin) {
        return true;
    }
    if url.starts_with("http://") || url.starts_with("https://") {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    false
}
