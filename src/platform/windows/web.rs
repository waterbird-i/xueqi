//! 桌面通过 DirectComposition 连接透明 WebView2，不生成可获得焦点的浏览器子窗口。
//! 设置页使用可操作的普通控制器。两个控制器都没有任意导航和主机对象权限。
use super::{Event, post, wide};
use ::windows::{
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::DirectComposition::*,
        System::Com::{STGM_CREATE, STGM_SHARE_EXCLUSIVE, STGM_WRITE},
        UI::Shell::SHCreateStreamOnFileEx,
    },
    core::{Interface, PCWSTR, PWSTR, Result as WinResult, w},
};
use std::{cell::Cell, io, os::windows::ffi::OsStrExt, path::Path, rc::Rc, sync::mpsc};
use webview2_com::{
    CapturePreviewCompletedHandler, CoTaskMemPWSTR, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2CompositionControllerCompletedHandler,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    Microsoft::Web::WebView2::Win32::*, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler, ProcessFailedEventHandler,
    WebMessageReceivedEventHandler,
};
fn error(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}
pub(super) fn environment(root: &Path) -> io::Result<ICoreWebView2Environment> {
    let cache = root.join("EdgeView-Rust");
    let path: Vec<u16> = cache.as_os_str().encode_wide().chain(Some(0)).collect();
    let (tx, rx) = mpsc::channel();
    let options: ICoreWebView2EnvironmentOptions = CoreWebView2EnvironmentOptions::default().into();
    unsafe {
        options.SetAdditionalBrowserArguments(w!(
            "--disable-background-networking --disable-sync --no-first-run"
        ))
    }
    .map_err(error)?;
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                PCWSTR(path.as_ptr()),
                &options,
                &handler,
            )
            .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |status, result| {
            status?;
            let _ = tx.send(result);
            Ok(())
        }),
    )
    .map_err(error)?;
    rx.recv()
        .map_err(error)?
        .ok_or_else(|| io::Error::other("需要 Microsoft Edge WebView2 运行时"))
}
struct Composition {
    _device: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    _controller: ICoreWebView2CompositionController,
}
pub(super) struct Web {
    controller: ICoreWebView2Controller,
    view: ICoreWebView2,
    _composition: Option<Composition>,
    document: Rc<Cell<Document>>,
}
fn composition(
    env: &ICoreWebView2Environment,
    hwnd: HWND,
) -> io::Result<(ICoreWebView2Controller, Composition)> {
    let (tx, rx) = mpsc::channel();
    let env: ICoreWebView2Environment3 = env.cast().map_err(error)?;
    CreateCoreWebView2CompositionControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            env.CreateCoreWebView2CompositionController(hwnd, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |status, c| {
            status?;
            let _ = tx.send(c);
            Ok(())
        }),
    )
    .map_err(error)?;
    let c = rx
        .recv()
        .map_err(error)?
        .ok_or_else(|| io::Error::other("无法初始化透明合成控制器"))?;
    let controller = c.cast().map_err(error)?;
    unsafe {
        let device: IDCompositionDevice = DCompositionCreateDevice(None).map_err(error)?;
        let target = device.CreateTargetForHwnd(hwnd, true).map_err(error)?;
        let visual = device.CreateVisual().map_err(error)?;
        target.SetRoot(&visual).map_err(error)?;
        c.SetRootVisualTarget(&visual).map_err(error)?;
        device.Commit().map_err(error)?;
        Ok((
            controller,
            Composition {
                _device: device,
                _target: target,
                _visual: visual,
                _controller: c,
            },
        ))
    }
}
fn windowed(env: &ICoreWebView2Environment, hwnd: HWND) -> io::Result<ICoreWebView2Controller> {
    let env = env.clone();
    let (tx, rx) = mpsc::channel();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            env.CreateCoreWebView2Controller(hwnd, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |status, c| {
            status?;
            let _ = tx.send(c);
            Ok(())
        }),
    )
    .map_err(error)?;
    rx.recv()
        .map_err(error)?
        .ok_or_else(|| io::Error::other("无法初始化设置页"))
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Document {
    Pending,
    Local,
    Closed,
}
fn register(
    web: &ICoreWebView2,
    id: u64,
    document: Rc<Cell<Document>>,
    html: &str,
) -> WinResult<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    // Some WebView2 runtimes report the full NavigateToString data URI instead of about:blank.
    // Match exactly the bytes supplied by the host, never arbitrary data: navigations.
    let initial = format!(
        "data:text/html;charset=utf-8;base64,{}",
        STANDARD.encode(html.as_bytes())
    );
    unsafe {
        let settings = web.Settings()?;
        settings.SetIsWebMessageEnabled(true)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        settings.SetIsBuiltInErrorPageEnabled(false)?;
        if let Ok(s) = settings.cast::<ICoreWebView2Settings3>() {
            s.SetAreBrowserAcceleratorKeysEnabled(false)?;
        }
        if let Ok(s) = settings.cast::<ICoreWebView2Settings6>() {
            s.SetIsSwipeNavigationEnabled(false)?;
        }
        let mut token = 0;
        let navigation = document.clone();
        web.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let mut uri = PWSTR::null();
                    a.Uri(&mut uri)?;
                    let uri = CoTaskMemPWSTR::from(uri).to_string();
                    if (uri == "about:blank" || uri == initial)
                        && navigation.get() == Document::Pending
                    {
                        navigation.set(Document::Local);
                    } else {
                        a.SetCancel(true)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    a.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        let active = document.clone();
        web.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                if active.replace(Document::Closed) != Document::Closed {
                    super::input::cancel_web(id);
                    post(Event::Lost(id));
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                if document.get() != Document::Local {
                    return Ok(());
                }
                if let Some(a) = args {
                    let mut uri = PWSTR::null();
                    a.Source(&mut uri)?;
                    if CoTaskMemPWSTR::from(uri).to_string() != "about:blank" {
                        return Ok(());
                    }
                    let mut raw = PWSTR::null();
                    a.TryGetWebMessageAsString(&mut raw)?;
                    let message = CoTaskMemPWSTR::from(raw).to_string();
                    post(Event::Web(id, message));
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}
impl Web {
    pub fn new(
        env: &ICoreWebView2Environment,
        id: u64,
        parent: windows_sys::Win32::Foundation::HWND,
        html: &str,
        acrylic: bool,
    ) -> io::Result<Self> {
        let hwnd = HWND(parent);
        let (controller, composition) = if super::page_role(id) != super::SKY {
            (windowed(env, hwnd)?, None)
        } else {
            let (control, composition) = composition(env, hwnd)?;
            (control, Some(composition))
        };
        unsafe {
            let background = if super::page_role(id) == super::SKY || acrylic {
                COREWEBVIEW2_COLOR::default()
            } else {
                COREWEBVIEW2_COLOR {
                    A: 255,
                    R: 13,
                    G: 21,
                    B: 38,
                }
            };
            let colors = controller
                .cast::<ICoreWebView2Controller2>()
                .map_err(error)?;
            colors
                .SetDefaultBackgroundColor(background)
                .map_err(error)?;
            let mut actual = COREWEBVIEW2_COLOR::default();
            colors.DefaultBackgroundColor(&mut actual).map_err(error)?;
            if actual.A != background.A {
                controller.Close().map_err(error)?;
                return Err(io::Error::other("WebView2 透明度回读不符"));
            }
            if let Ok(c) = controller.cast::<ICoreWebView2Controller4>() {
                c.SetAllowExternalDrop(false).map_err(error)?;
            }
            if let Ok(c) = controller.cast::<ICoreWebView2Controller3>() {
                c.SetShouldDetectMonitorScaleChanges(true).map_err(error)?;
                c.SetBoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS)
                    .map_err(error)?;
            }
            let view = controller.CoreWebView2().map_err(error)?;
            let document = Rc::new(Cell::new(Document::Pending));
            register(&view, id, document.clone(), html).map_err(error)?;
            view.NavigateToString(PCWSTR(wide(html).as_ptr()))
                .map_err(error)?;
            Ok(Self {
                controller,
                view,
                _composition: composition,
                document,
            })
        }
    }
    pub fn browser_pid(&self) -> Option<u32> {
        let mut pid = 0;
        unsafe {
            self.view.BrowserProcessId(&mut pid).ok()?;
        }
        (pid != 0).then_some(pid)
    }
    pub fn background_alpha(&self) -> Option<u8> {
        let mut actual = COREWEBVIEW2_COLOR::default();
        unsafe {
            self.controller
                .cast::<ICoreWebView2Controller2>()
                .ok()?
                .DefaultBackgroundColor(&mut actual)
                .ok()?;
        }
        Some(actual.A)
    }
    pub fn resize(&self, width: i32, height: i32, shown: bool, focus: bool) -> WinResult<()> {
        unsafe {
            self.controller.SetBounds(RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            })?;
            self.controller.NotifyParentWindowPositionChanged()?;
            self.controller.SetIsVisible(shown)?;
            if focus {
                self.controller
                    .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)?;
            }
        }
        Ok(())
    }
    pub fn send(&self, data: &str) -> WinResult<()> {
        unsafe {
            self.view
                .PostWebMessageAsString(PCWSTR(wide(data).as_ptr()))
        }
    }
    pub fn capture(&self, path: &Path) -> io::Result<()> {
        if path.exists() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            let file = SHCreateStreamOnFileEx(
                PCWSTR(path.as_ptr()),
                (STGM_WRITE | STGM_CREATE | STGM_SHARE_EXCLUSIVE).0,
                0,
                true,
                None,
            )
            .map_err(error)?;
            let sink = file.clone();
            self.view
                .CapturePreview(
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                    &file,
                    &CapturePreviewCompletedHandler::create(Box::new(move |status| {
                        drop(sink);
                        post(Event::Snapshot(name, status.is_ok()));
                        Ok(())
                    })),
                )
                .map_err(error)
        }
    }
}
impl Drop for Web {
    fn drop(&mut self) {
        self.document.set(Document::Closed);
        unsafe {
            let _ = self.controller.Close();
        }
    }
}
