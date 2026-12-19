use std::borrow::Cow;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

use mako_render::Screenshot;

pub type Sink = Box<dyn FnMut(&Screenshot) -> Result<(), String> + Send>;
type Done = Box<dyn FnOnce(Result<(), String>) + Send>;

struct Request {
    shot: Arc<Screenshot>,
    done: Done,
}

pub struct ImageClipboard {
    sink: Option<Sink>,
    requests: Option<Sender<Request>>,
}

impl ImageClipboard {
    pub fn new(sink: Sink) -> Self {
        Self {
            sink: Some(sink),
            requests: None,
        }
    }

    pub fn system() -> Self {
        Self::new(Box::new(system_sink()))
    }

    pub fn copy(
        &mut self,
        shot: Arc<Screenshot>,
        done: impl FnOnce(Result<(), String>) + Send + 'static,
    ) {
        let request = Request {
            shot,
            done: Box::new(done),
        };
        if self.requests.is_none() {
            let Some(mut sink) = self.sink.take() else {
                (request.done)(Err("The clipboard is not available".into()));
                return;
            };
            let (sender, receiver) = channel::<Request>();
            let spawned = std::thread::Builder::new()
                .name("image-clipboard".into())
                .spawn(move || {
                    for request in receiver {
                        let result = sink(&request.shot);
                        (request.done)(result);
                    }
                });
            if let Err(error) = spawned {
                log::warn!("cannot start the clipboard thread: {error}");
                (request.done)(Err("The clipboard is not available".into()));
                return;
            }
            self.requests = Some(sender);
        }
        if let Some(requests) = &self.requests
            && let Err(failed) = requests.send(request)
        {
            (failed.0.done)(Err("The clipboard is not available".into()));
        }
    }
}

fn expected_len(shot: &Screenshot) -> Option<usize> {
    (shot.width as usize)
        .checked_mul(shot.height as usize)?
        .checked_mul(4)
}

fn short(error: &arboard::Error) -> String {
    log::warn!("cannot copy the screenshot: {error}");
    match error {
        arboard::Error::ClipboardOccupied => "The clipboard is busy".into(),
        arboard::Error::ClipboardNotSupported => "The clipboard is not available".into(),
        _ => "Cannot copy the image".into(),
    }
}

fn system_sink() -> impl FnMut(&Screenshot) -> Result<(), String> + Send {
    let mut clipboard: Option<arboard::Clipboard> = None;
    move |shot| {
        if shot.width == 0 || shot.height == 0 || expected_len(shot) != Some(shot.rgba.len()) {
            return Err("The screenshot is invalid".into());
        }
        let clipboard = match &mut clipboard {
            Some(clipboard) => clipboard,
            slot @ None => slot.insert(arboard::Clipboard::new().map_err(|e| short(&e))?),
        };
        clipboard
            .set_image(arboard::ImageData {
                width: shot.width as usize,
                height: shot.height as usize,
                bytes: Cow::Borrowed(&shot.rgba),
            })
            .map_err(|e| short(&e))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;

    fn shot() -> Arc<Screenshot> {
        Arc::new(Screenshot {
            width: 2,
            height: 1,
            rgba: vec![1, 2, 3, 255, 4, 5, 6, 255],
        })
    }

    #[test]
    fn the_sink_receives_the_image_off_the_calling_thread() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink_seen = Arc::clone(&seen);
        let mut clipboard = ImageClipboard::new(Box::new(move |shot| {
            sink_seen.lock().map_err(|_| "poisoned".to_string())?.push((
                shot.width,
                shot.height,
                std::thread::current().id(),
            ));
            Ok(())
        }));
        let (sender, receiver) = channel();
        clipboard.copy(shot(), move |result| {
            let _ = sender.send(result);
        });
        assert_eq!(receiver.recv_timeout(Duration::from_secs(5)), Ok(Ok(())));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!((seen[0].0, seen[0].1), (2, 1));
        assert_ne!(seen[0].2, std::thread::current().id());
    }

    #[test]
    fn a_failing_sink_reports_its_error_and_later_copies_still_run() {
        let mut calls = 0;
        let mut clipboard = ImageClipboard::new(Box::new(move |_| {
            calls += 1;
            if calls == 1 {
                Err("The clipboard is busy".into())
            } else {
                Ok(())
            }
        }));
        let (sender, receiver) = channel();
        for _ in 0..2 {
            let sender = sender.clone();
            clipboard.copy(shot(), move |result| {
                let _ = sender.send(result);
            });
        }
        assert_eq!(
            receiver.recv_timeout(Duration::from_secs(5)),
            Ok(Err("The clipboard is busy".to_string()))
        );
        assert_eq!(receiver.recv_timeout(Duration::from_secs(5)), Ok(Ok(())));
    }

    #[test]
    fn image_sizes_are_checked_without_overflow() {
        let good = Screenshot {
            width: 3,
            height: 2,
            rgba: vec![0; 24],
        };
        assert_eq!(expected_len(&good), Some(24));
        let huge = Screenshot {
            width: u32::MAX,
            height: u32::MAX,
            rgba: Vec::new(),
        };
        assert_eq!(expected_len(&huge), None);
    }
}
