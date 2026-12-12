//! The CoreApplication view: IFrameworkViewSource and IFrameworkView, with the windows crate's
//! `#[implement]`. CoreApplication calls Initialize, SetWindow, Load, then Run on the view's own
//! thread; Run owns the frame loop until the window closes.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use windows::ApplicationModel::Activation::{IActivatedEventArgs, LaunchActivatedEventArgs};
use windows::ApplicationModel::Core::{
    CoreApplication, CoreApplicationView, IFrameworkView, IFrameworkView_Impl, IFrameworkViewSource,
    IFrameworkViewSource_Impl,
};
use windows::ApplicationModel::SuspendingEventArgs;
use windows::Foundation::{EventHandler, TypedEventHandler};
use windows::UI::Core::{
    CoreWindow, CoreWindowEventArgs, VisibilityChangedEventArgs, WindowSizeChangedEventArgs,
};
use windows::core::{HSTRING, IInspectable, Interface, Ref, Result, implement};

use crate::probes::ThreadInfo;
use crate::report;

/// What the window's event handlers tell the frame loop.
#[derive(Default)]
pub struct WindowState {
    pub visible: AtomicBool,
    pub closed: AtomicBool,
    pub resized: AtomicBool,
    pub suspensions: AtomicU32,
}

#[implement(IFrameworkViewSource)]
pub struct ViewSource;

impl IFrameworkViewSource_Impl for ViewSource_Impl {
    fn CreateView(&self) -> Result<IFrameworkView> {
        Ok(View::default().into())
    }
}

#[implement(IFrameworkView)]
#[derive(Default)]
struct View {
    window: RefCell<Option<CoreWindow>>,
    state: Arc<WindowState>,
}

impl IFrameworkView_Impl for View_Impl {
    fn Initialize(&self, view: Ref<CoreApplicationView>) -> Result<()> {
        report::section("IFrameworkView::Initialize");
        report::kv("thread", ThreadInfo::current());

        view.ok()?.Activated(&TypedEventHandler::<CoreApplicationView, IActivatedEventArgs>::new(
            |_, args| {
                if let Some(args) = args.as_ref() {
                    report::line(format!("  [t={:.2}s] activated: kind {:?}", report::elapsed(), args.Kind()?.0));
                    if let Ok(launch) = args.cast::<LaunchActivatedEventArgs>() {
                        report::line(format!(
                            "  [t={:.2}s] launch arguments {:?}, tile {:?}",
                            report::elapsed(),
                            launch.Arguments().unwrap_or_default().to_string(),
                            launch.TileId().unwrap_or_default().to_string(),
                        ));
                    }
                }
                Ok(())
            },
        ))?;

        let state = self.state.clone();
        CoreApplication::Suspending(&EventHandler::<SuspendingEventArgs>::new(move |_, args| {
            state.suspensions.fetch_add(1, Ordering::Relaxed);
            let deadline = args
                .as_ref()
                .and_then(|a| a.SuspendingOperation().ok())
                .and_then(|op| op.Deadline().ok())
                .map(|d| d.UniversalTime)
                .unwrap_or_default();
            report::line(format!("  [t={:.2}s] SUSPENDING (deadline {deadline})", report::elapsed()));
            Ok(())
        }))?;
        CoreApplication::Resuming(&EventHandler::<IInspectable>::new(|_, _| {
            report::line(format!("  [t={:.2}s] RESUMING", report::elapsed()));
            Ok(())
        }))?;
        Ok(())
    }

    fn SetWindow(&self, window: Ref<CoreWindow>) -> Result<()> {
        let window = window.ok()?.clone();
        report::section("IFrameworkView::SetWindow");
        report::kv("thread", ThreadInfo::current());

        let state = self.state.clone();
        window.SizeChanged(&TypedEventHandler::<CoreWindow, WindowSizeChangedEventArgs>::new(
            move |_, args| {
                if let Some(args) = args.as_ref() {
                    let size = args.Size()?;
                    report::line(format!(
                        "  [t={:.2}s] window size changed: {} x {} (view pixels)",
                        report::elapsed(),
                        size.Width,
                        size.Height
                    ));
                }
                state.resized.store(true, Ordering::Release);
                Ok(())
            },
        ))?;

        let state = self.state.clone();
        window.VisibilityChanged(&TypedEventHandler::<CoreWindow, VisibilityChangedEventArgs>::new(
            move |_, args| {
                let visible = args.as_ref().map(|a| a.Visible()).transpose()?.unwrap_or(true);
                report::line(format!("  [t={:.2}s] visible: {visible}", report::elapsed()));
                state.visible.store(visible, Ordering::Release);
                Ok(())
            },
        ))?;

        let state = self.state.clone();
        window.Closed(&TypedEventHandler::<CoreWindow, CoreWindowEventArgs>::new(move |_, _| {
            report::line(format!("  [t={:.2}s] window closed", report::elapsed()));
            state.closed.store(true, Ordering::Release);
            Ok(())
        }))?;

        self.state.visible.store(window.Visible().unwrap_or(true), Ordering::Release);
        *self.window.borrow_mut() = Some(window);
        Ok(())
    }

    fn Load(&self, entry_point: &HSTRING) -> Result<()> {
        report::section("IFrameworkView::Load");
        report::kv("entry point", entry_point);
        Ok(())
    }

    fn Run(&self) -> Result<()> {
        let window = match self.window.borrow().clone() {
            Some(window) => window,
            None => CoreWindow::GetForCurrentThread()?,
        };
        crate::render::run(&window, self.state.clone())
    }

    fn Uninitialize(&self) -> Result<()> {
        report::line(format!("  [t={:.2}s] IFrameworkView::Uninitialize", report::elapsed()));
        Ok(())
    }
}
