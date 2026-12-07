// SPDX-License-Identifier: MPL-2.0
//! OT-61 N1: the fetch shim (`docs/THINK-2026-12-06-ot61-net-pages.md` §4).
//!
//! It answers the script thread's resource channel in place of Servo's `net`
//! crate, which we don't vendor. A fetch becomes the fetch broker's FETCH
//! (`fetch_proto::wire`), and the broker's HEAD, BODYs and END (or ERROR)
//! become Servo's `ProcessResponse`, `ProcessResponseChunk`s and
//! `ProcessResponseEOF`. The broker serves one request at a time, so fetches
//! wait in a FIFO. It runs on the host's pump thread, with no thread or lock of
//! its own beyond the log it shares with the probe: each pump pass hands it the
//! resource messages, then it polls the broker with `try_recv`.
//!
//! The calls script makes and waits on are answered here too: the cookie
//! string (none, since the broker keeps no jar) and history states (stored by
//! id). Prefetches are dropped: the broker would fetch them twice.

use std::collections::{HashMap, VecDeque};
use std::io::ErrorKind;
use std::os::neoplutarch::channel;
use std::os::neoplutarch::io::RawHandle;
use std::sync::{Arc, Mutex};

use fetch_proto::wire::{self, Method, Msg};
use net_traits::http_status::HttpStatus;
use net_traits::request::RequestId;
use net_traits::{
    CoreResourceMsg, FetchChannels, FetchMetadata, FetchResponseMsg, Metadata, NetworkError,
    ResourceFetchTiming, ResourceTimingType,
};
use servo_base::generic_channel::GenericCallback;
use servo_base::id::HistoryStateId;
use servo_url::ServoUrl;

use crate::fetch_logic::{self, FetchRecord, Outcome};
use crate::host::ResourceHook;

/// What the shim did, for the probe's checks once the load is over.
#[derive(Default)]
pub struct ShimLog {
    /// Every fetch sent to the broker, in order, and how it ended.
    pub fetches: Vec<FetchRecord>,
    /// Cookie-string requests answered (with none).
    pub cookie_answers: usize,
    /// History states stored by `SetHistoryState`, as their bytes' lengths.
    pub states_stored: usize,
    /// Prefetches dropped.
    pub prefetches_dropped: usize,
    /// Resource messages the shim had no answer for (their names).
    pub unanswered: Vec<String>,
}

/// One fetch waiting for the broker.
struct Waiting {
    id: RequestId,
    url: String,
    navigation: bool,
    callback: GenericCallback<FetchResponseMsg>,
}

/// The fetch the broker is serving.
struct Serving {
    wire_id: u32,
    fetch: Waiting,
    /// Its index in the log.
    record: usize,
    /// Script cancelled it; the broker ignores CANCEL, so its replies are
    /// drained and dropped (THINK §5, T4).
    cancelled: bool,
}

pub struct Shim {
    tag: &'static str,
    broker: RawHandle,
    /// Set once the broker's channel failed: every fetch then ends in a
    /// network error (CP-53).
    broker_gone: bool,
    queue: VecDeque<Waiting>,
    serving: Option<Serving>,
    next_wire_id: u32,
    states: HashMap<HistoryStateId, Vec<u8>>,
    buf: Vec<u8>,
    log: Arc<Mutex<ShimLog>>,
}

impl Shim {
    pub fn new(tag: &'static str, broker: RawHandle, log: Arc<Mutex<ShimLog>>) -> Shim {
        Shim {
            tag,
            broker,
            broker_gone: false,
            queue: VecDeque::new(),
            serving: None,
            next_wire_id: 1,
            states: HashMap::new(),
            buf: vec![0u8; wire::RECV_BUF],
            log,
        }
    }

    fn log(&self) -> std::sync::MutexGuard<'_, ShimLog> {
        self.log.lock().expect("the shim log")
    }

    /// Send the next waiting fetch, if the broker is free.
    fn start_next(&mut self) {
        if self.serving.is_some() {
            return;
        }
        let Some(fetch) = self.queue.pop_front() else {
            return;
        };
        let tag = self.tag;
        let wire_id = self.next_wire_id;
        self.next_wire_id += 1;
        let record = {
            let mut log = self.log();
            log.fetches.push(FetchRecord {
                url: fetch.url.clone(),
                outcome: Outcome::Pending,
            });
            log.fetches.len() - 1
        };
        println!(
            "{tag} shim: FETCH {wire_id} {} ({})",
            fetch.url,
            if fetch.navigation {
                "navigation"
            } else {
                "subresource"
            }
        );
        let sent = !self.broker_gone
            && wire::encode(&Msg::Fetch {
                id: wire_id,
                method: Method::Get,
                url: fetch.url.clone(),
                headers: Vec::new(),
            })
            .ok()
            .is_some_and(|bytes| channel::send(self.broker, &bytes).is_ok());
        let serving = Serving {
            wire_id,
            fetch,
            record,
            cancelled: false,
        };
        if sent {
            self.serving = Some(serving);
        } else {
            println!("{tag} shim: FETCH {wire_id} not sent: the broker's channel is gone");
            self.broker_gone = true;
            self.fail(serving, "the broker's channel is gone".into(), None);
        }
    }

    /// End `serving` with a network error. `code` is the broker's, if it sent one.
    fn fail(&mut self, serving: Serving, reason: String, code: Option<u8>) {
        let id = serving.fetch.id;
        // Code 0: no broker code (the shim's own failure).
        self.log().fetches[serving.record].outcome = Outcome::Error(code.unwrap_or(0));
        if serving.cancelled {
            return;
        }
        let error = NetworkError::ResourceLoadError(reason);
        let callback = &serving.fetch.callback;
        let _ = callback.send(FetchResponseMsg::ProcessResponse(id, Err(error.clone())));
        let _ = callback.send(FetchResponseMsg::ProcessResponseEOF(
            id,
            Err(error),
            ResourceFetchTiming::new(ResourceTimingType::Error),
        ));
    }

    /// One reply from the broker, for the fetch it is serving.
    fn reply(&mut self, msg: Msg) {
        let tag = self.tag;
        let Some(serving) = self.serving.as_mut() else {
            println!("{tag} shim: a broker reply with no fetch in flight: {msg:?}");
            return;
        };
        let wire_id = serving.wire_id;
        let reply_id = match &msg {
            Msg::Head { id, .. }
            | Msg::Body { id, .. }
            | Msg::End { id }
            | Msg::Error { id, .. } => *id,
            Msg::Fetch { .. } | Msg::Cancel { .. } => {
                println!("{tag} shim: the broker sent a request message: {msg:?}");
                return;
            }
        };
        if reply_id != wire_id {
            println!("{tag} shim: a reply for {reply_id} while serving {wire_id}, dropped");
            return;
        }
        let id = serving.fetch.id;
        match msg {
            Msg::Head {
                status,
                headers,
                final_url,
                ..
            } => {
                let mime = fetch_logic::content_type(
                    headers.iter().map(|h| (h.name.as_str(), h.value.as_str())),
                )
                .map(str::to_owned);
                println!(
                    "{tag} shim: HEAD {wire_id} status={status} final_url={final_url} content_type={mime:?}"
                );
                self.log.lock().expect("the shim log").fetches[serving.record].outcome =
                    Outcome::Body {
                        status,
                        final_url: final_url.clone(),
                        content_type: mime.clone(),
                        bytes: 0,
                    };
                if serving.cancelled {
                    return;
                }
                let Ok(url) = ServoUrl::parse(&final_url) else {
                    let serving = self.serving.take().expect("serving");
                    return self.fail(serving, format!("bad final URL {final_url}"), None);
                };
                // No `location_url`: the broker already followed the redirect,
                // so script must not fetch again (THINK §5, T2).
                let mut meta = Metadata::default(url);
                meta.status = HttpStatus::new_raw(status, Vec::new());
                let parsed = mime.as_deref().and_then(|m| m.parse::<mime::Mime>().ok());
                meta.set_content_type(parsed.as_ref());
                let _ = serving
                    .fetch
                    .callback
                    .send(FetchResponseMsg::ProcessResponse(
                        id,
                        Ok(FetchMetadata::Unfiltered(meta)),
                    ));
            }
            Msg::Body { data, .. } => {
                let record = serving.record;
                if let Outcome::Body { bytes, .. } =
                    &mut self.log.lock().expect("the shim log").fetches[record].outcome
                {
                    *bytes += data.len();
                }
                if !serving.cancelled {
                    let _ = serving
                        .fetch
                        .callback
                        .send(FetchResponseMsg::ProcessResponseChunk(id, data.into()));
                }
            }
            Msg::End { .. } => {
                let serving = self.serving.take().expect("serving");
                println!("{tag} shim: END {wire_id}");
                if !serving.cancelled {
                    let timing = if serving.fetch.navigation {
                        ResourceTimingType::Navigation
                    } else {
                        ResourceTimingType::Resource
                    };
                    let _ = serving
                        .fetch
                        .callback
                        .send(FetchResponseMsg::ProcessResponseEOF(
                            id,
                            Ok(()),
                            ResourceFetchTiming::new(timing),
                        ));
                }
            }
            Msg::Error { code, .. } => {
                let serving = self.serving.take().expect("serving");
                println!("{tag} shim: ERROR {wire_id} {code:?}");
                self.fail(serving, format!("fetch broker: {code:?}"), Some(code as u8));
            }
            Msg::Fetch { .. } | Msg::Cancel { .. } => unreachable!("returned above"),
        }
    }
}

impl ResourceHook for Shim {
    fn request(&mut self, msg: CoreResourceMsg) {
        let tag = self.tag;
        match msg {
            CoreResourceMsg::Fetch(builder, FetchChannels::ResponseMsg(callback)) => {
                let navigation = builder.mode == net_traits::request::RequestMode::Navigate;
                self.queue.push_back(Waiting {
                    id: builder.id,
                    url: builder.url.as_str().to_owned(),
                    navigation,
                    callback,
                });
            }
            CoreResourceMsg::Fetch(builder, FetchChannels::Prefetch) => {
                println!("{tag} shim: prefetch of {} dropped", builder.url.as_str());
                self.log().prefetches_dropped += 1;
            }
            CoreResourceMsg::Fetch(builder, FetchChannels::WebSocket { .. }) => {
                println!("{tag} shim: websocket to {} refused", builder.url.as_str());
                self.log().unanswered.push("Fetch(WebSocket)".into());
            }
            CoreResourceMsg::Cancel(ids) => {
                for id in ids {
                    if let Some(i) = self.queue.iter().position(|w| w.id == id) {
                        self.queue.remove(i);
                        println!("{tag} shim: a waiting fetch was cancelled before it was sent");
                    } else if let Some(s) = self.serving.as_mut().filter(|s| s.fetch.id == id) {
                        s.cancelled = true;
                        println!(
                            "{tag} shim: FETCH {} cancelled; its replies are dropped",
                            s.wire_id
                        );
                    }
                }
            }
            // N-3: `document.cookie` waits for this answer.
            CoreResourceMsg::GetCookieStringForUrl(url, reply, _) => {
                let sent = reply.send(None).is_ok();
                println!(
                    "{tag} shim: cookie string for {} = none (sent: {sent})",
                    url.as_str()
                );
                self.log().cookie_answers += 1;
            }
            CoreResourceMsg::GetCookiesForUrl(url, reply, _) => {
                let sent = reply.send(Vec::new()).is_ok();
                println!(
                    "{tag} shim: cookies for {} = none (sent: {sent})",
                    url.as_str()
                );
                self.log().cookie_answers += 1;
            }
            // N-4: the state `replaceState` stores, and its readback.
            CoreResourceMsg::SetHistoryState(id, state) => {
                println!(
                    "{tag} shim: history state {id:?} stored ({} bytes)",
                    state.len()
                );
                self.states.insert(id, state);
                self.log().states_stored += 1;
            }
            CoreResourceMsg::GetHistoryState(id, reply) => {
                let state = self.states.get(&id).cloned();
                println!("{tag} shim: history state {id:?} read: {}", state.is_some());
                let _ = reply.send(state);
            }
            CoreResourceMsg::RemoveHistoryStates(ids) => {
                for id in ids {
                    self.states.remove(&id);
                }
            }
            other => {
                let mut name = format!("{other:?}");
                name.truncate(name.find('(').unwrap_or(name.len()));
                self.log().unanswered.push(name);
            }
        }
        self.start_next();
    }

    fn poll(&mut self) {
        let tag = self.tag;
        while self.serving.is_some() {
            match channel::try_recv(self.broker, &mut self.buf) {
                Ok(n) => match wire::decode(&self.buf[..n]) {
                    Ok(msg) => self.reply(msg),
                    Err(e) => println!("{tag} shim: a malformed broker reply: {e:?}"),
                },
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => {
                    // CP-53: the broker died or closed its end. The fetch in
                    // flight, and every one waiting, ends in a network error.
                    println!("{tag} shim: the broker's channel failed: {e:?}");
                    self.broker_gone = true;
                    if let Some(serving) = self.serving.take() {
                        self.fail(serving, "the fetch broker is gone".into(), None);
                    }
                }
            }
        }
        self.start_next();
    }
}
