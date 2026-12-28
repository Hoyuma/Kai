//! プロジェクトの変化を裏で見張る。MCP など、別のプロセスの編集もここから画面へ届く。

use kai_core::finals::Final;
use kai_core::geom::Model;
use kai_core::job::Job;
use kai_core::model::Revision;
use kai_core::store::Snapshot;
use kai_core::{Kai, KaiError, Store};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// モデル 1 つの、最後の決定。決め直すときに `seq` を渡す
#[derive(Clone, PartialEq)]
pub struct Decision {
    pub seq: u64,
    pub last: Result<Option<Final>, KaiError>,
}

pub enum News {
    Scene(Box<Snapshot>),
    Revisions(HashMap<String, Vec<Revision>>),
    Jobs(Vec<Job>),
    Reviews(Vec<kai_core::review::Review>),
    Finals(HashMap<String, Decision>),
    Model(String, Result<Arc<Model>, KaiError>),
    Trouble(KaiError),
}

pub struct Watch {
    pub news: Receiver<News>,
    /// 今の版のほかに読んでおきたいリビジョン (比較用)
    pub extra: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn start(kai: Kai, store: Store, ctx: eframe::egui::Context) -> Watch {
    let (tx, news) = channel();
    let extra: Arc<Mutex<Vec<String>>> = Arc::default();
    let stop: Arc<AtomicBool> = Arc::default();
    let (e, s) = (extra.clone(), stop.clone());
    std::thread::spawn(move || {
        let mut state = Loop {
            kai,
            store,
            tx,
            seen: None,
            assets: vec![],
            wanted: vec![],
            loaded: HashSet::new(),
            jobs: vec![],
            reviews: vec![],
            finals: HashMap::new(),
            trouble: None,
        };
        while !s.load(Ordering::Relaxed) {
            match state.step(&e, &s) {
                Ok(true) => ctx.request_repaint(),
                Ok(false) => {}
                Err(()) => return,
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    });
    Watch { news, extra, stop }
}

struct Loop {
    kai: Kai,
    store: Store,
    tx: Sender<News>,
    seen: Option<(u64, Vec<(String, u64)>)>,
    assets: Vec<String>,
    wanted: Vec<String>,
    loaded: HashSet<String>,
    jobs: Vec<Job>,
    reviews: Vec<kai_core::review::Review>,
    finals: HashMap<String, Decision>,
    trouble: Option<KaiError>,
}

impl Loop {
    fn send(&self, n: News) -> Result<(), ()> {
        self.tx.send(n).map_err(drop)
    }

    fn step(&mut self, extra: &Mutex<Vec<String>>, stop: &AtomicBool) -> Result<bool, ()> {
        let mut changed = false;
        match self.store.stamp() {
            Ok(g) if self.seen.as_ref() == Some(&g) => {}
            Ok(now) => match self.store.load() {
                Ok(snap) => {
                    self.seen = Some(now);
                    self.assets = snap.state.assets.iter().map(|a| a.id.clone()).collect();
                    self.wanted = snap.state.assets.iter().map(|a| a.current.clone()).collect();
                    let revs = snap.state.assets.iter().map(|a| (a.id.clone(), self.store.revisions(&a.id).unwrap_or_default())).collect();
                    self.send(News::Revisions(revs))?;
                    self.send(News::Scene(Box::new(snap)))?;
                    self.trouble = None;
                    changed = true;
                }
                Err(e) => changed |= self.report(e)?,
            },
            Err(e) => changed |= self.report(e)?,
        }
        if let Ok(jobs) = self.store.jobs()
            && jobs != self.jobs
        {
            self.jobs = jobs.clone();
            self.send(News::Jobs(jobs))?;
            changed = true;
        }
        if let Ok(r) = self.store.reviews()
            && r != self.reviews
        {
            self.reviews = r.clone();
            self.send(News::Reviews(r))?;
            changed = true;
        }
        let decision = |id: &String| Some((id.clone(), Decision { seq: self.store.final_seq(id).ok()?, last: self.store.last_final(id) }));
        let finals: HashMap<String, Decision> = self.assets.iter().filter_map(decision).collect();
        if finals != self.finals {
            self.finals = finals.clone();
            self.send(News::Finals(finals))?;
            changed = true;
        }
        let ids: Vec<String> = self.wanted.iter().cloned().chain(extra.lock().unwrap().iter().cloned()).collect();
        for id in ids {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            if self.loaded.insert(id.clone()) {
                let m = self.store.revision(&id).and_then(|r| self.kai.model(&self.store, &r));
                self.send(News::Model(id, m))?;
                changed = true;
            }
        }
        Ok(changed)
    }

    fn report(&mut self, e: KaiError) -> Result<bool, ()> {
        if self.trouble.as_ref() == Some(&e) {
            return Ok(false);
        }
        self.trouble = Some(e.clone());
        self.send(News::Trouble(e))?;
        Ok(true)
    }
}
