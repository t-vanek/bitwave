use crate::av1::Surface;
use crate::screen::Target;
use anyhow::Result;
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows_capture::{
    capture::{Context, GraphicsCaptureApiHandler},
    frame::Frame,
    graphics_capture_api::InternalCaptureControl,
};

// This path owns only a local image channel. It has no access to the room,
// encoder, audio capture, or transport.
pub struct Preview {
    _stop: mpsc::Sender<()>,
    images: mpsc::Receiver<Surface>,
}

impl Preview {
    pub fn start(target: Target) -> Self {
        let (stop, cancel) = mpsc::channel();
        let (tx, images) = mpsc::sync_channel(1);
        thread::spawn(move || {
            if crate::net::media_blocked() || cancel.try_recv() != Err(mpsc::TryRecvError::Empty) {
                return;
            }
            let Ok(control) = target.start::<PreviewCapture>(tx) else {
                return;
            };
            while cancel.recv_timeout(Duration::from_millis(350))
                == Err(mpsc::RecvTimeoutError::Timeout)
            {
                if crate::net::media_blocked() || control.is_finished() || !target.valid() {
                    break;
                }
            }
            let _ = control.stop();
        });
        Self {
            _stop: stop,
            images,
        }
    }

    pub fn poll(&self) -> Result<Option<Surface>, mpsc::TryRecvError> {
        match self.images.try_recv() {
            Ok(image) => Ok(Some(image)),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

struct PreviewCapture {
    filter: crate::av1::Filter,
    tx: mpsc::SyncSender<Surface>,
    last: Option<(Instant, (u32, u32))>,
}

impl GraphicsCaptureApiHandler for PreviewCapture {
    type Flags = mpsc::SyncSender<Surface>;
    type Error = anyhow::Error;
    fn new(ctx: Context<Self::Flags>) -> Result<Self> {
        Ok(Self {
            tx: ctx.flags,
            filter: Default::default(),
            last: None,
        })
    }
    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        control: InternalCaptureControl,
    ) -> Result<()> {
        if crate::net::media_blocked() {
            control.stop();
            return Ok(());
        }
        let now = Instant::now();
        let size = (frame.width(), frame.height());
        if size.0 < crate::video::MIN_FRAME
            || size.1 < crate::video::MIN_FRAME
            || self.last.is_some_and(|(last, previous)| {
                previous == size && now.duration_since(last) < Duration::from_millis(200)
            })
        {
            return Ok(());
        }
        self.last = Some((now, size));
        let (_, Some(image)) = self
            .filter
            .process(frame, 0, 0, true, crate::video::Color::Sdr8, 0)?
        else {
            return Ok(());
        };
        if matches!(
            self.tx.try_send(image),
            Err(mpsc::TrySendError::Disconnected(_))
        ) {
            control.stop();
        }
        Ok(())
    }
}
