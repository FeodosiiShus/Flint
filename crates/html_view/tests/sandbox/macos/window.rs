//! A page window as the app opens it, and what a test reads out of it.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, bail};
use block2::RcBlock;
use html_view::{
    mac::{PageSettings, PageWindow, open},
    sandbox::{self, Protections},
};
use objc2::runtime::AnyObject;
use objc2_foundation::{MainThreadMarker, NSDate, NSError, NSRunLoop, NSString};
use objc2_web_kit::WKContentWorld;

pub const STEP_TIMEOUT: Duration = Duration::from_secs(10);

pub fn pump(duration: Duration) {
    let until = Instant::now() + duration;
    while Instant::now() < until {
        NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.02));
    }
}

pub struct Opened {
    pub page: PageWindow,
    pub asked: Rc<RefCell<Vec<String>>>,
    mtm: MainThreadMarker,
}

impl Opened {
    pub fn new(source: &str, protections: Protections) -> Result<Self> {
        Self::themed(source, true, protections)
    }

    pub fn themed(source: &str, dark: bool, protections: Protections) -> Result<Self> {
        let mtm = MainThreadMarker::new().context("not on the main thread")?;
        let asked: Rc<RefCell<Vec<String>>> = Rc::default();
        let settings = PageSettings {
            title: "Test".to_string(),
            document: sandbox::document(
                source,
                dark,
                if dark {
                    "rgb(30 30 30)"
                } else {
                    "rgb(250 250 250)"
                },
                protections,
            ),
            dark,
            background: if dark { [0.12; 3] } else { [0.98; 3] },
            size: (640., 480.),
            protections,
        };
        let on_ask = {
            let asked = asked.clone();
            Rc::new(move |url| asked.borrow_mut().push(url))
        };
        let page = open(settings, Some(on_ask), mtm);
        Ok(Self { page, asked, mtm })
    }

    /// What `script` gives in the frame the page runs in, once the page is there.
    pub fn read(&self, script: &str) -> Result<String> {
        let started = Instant::now();
        loop {
            if let Some(value) = self.try_read(script)
                && !value.is_empty()
            {
                return Ok(value);
            }
            if started.elapsed() > STEP_TIMEOUT {
                bail!("no answer to {script}");
            }
            pump(Duration::from_millis(50));
        }
    }

    fn try_read(&self, script: &str) -> Option<String> {
        let (view, frame) = (self.page.web_view()?, self.page.page_frame()?);
        let answer: Rc<RefCell<Option<String>>> = Rc::default();
        let done = {
            let answer = answer.clone();
            RcBlock::new(move |value: *mut AnyObject, _error: *mut NSError| {
                // SAFETY: WebKit passes either a value or nil.
                let text = unsafe { value.as_ref() }
                    .and_then(|value| value.downcast_ref::<NSString>())
                    .map(ToString::to_string);
                answer.replace(Some(text.unwrap_or_default()));
            })
        };
        // SAFETY: on the main thread, with a frame of this view.
        unsafe {
            view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(script),
                Some(&frame),
                &WKContentWorld::pageWorld(self.mtm),
                Some(&done),
            );
        }
        let started = Instant::now();
        while answer.borrow().is_none() && started.elapsed() < Duration::from_secs(1) {
            pump(Duration::from_millis(20));
        }
        answer.take()
    }
}
