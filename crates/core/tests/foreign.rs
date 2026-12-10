//! Adoption proof for a project that ALREADY has its storage +
//! repository + commit notifications (shaped like utmelab's
//! `RepositoryRuntime`: a central `commit` that writes, then
//! publishes changed keys). Nothing from `sample-storage` or
//! sample-core's `Repository` is used: the queries layer sits on
//! the foreign repository through two small adapters written here —
//! its type as loader context `R`, and its commit bus as
//! `ChangeSource<Section>`.

use sample_core::queries::{ChangeSet, ChangeSource, Query, QueryManager, Status};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Profile,
    Lessons,
}

#[derive(Clone, Debug)]
struct ForeignCommit {
    keys: Vec<Section>,
}

type Listener = Arc<dyn Fn(&ForeignCommit) + Send + Sync>;

struct ForeignSub {
    listeners: Arc<Mutex<Vec<(u64, Listener)>>>,
    id: u64,
}

impl Drop for ForeignSub {
    fn drop(&mut self) {
        self.listeners
            .lock()
            .unwrap()
            .retain(|(id, _)| *id != self.id);
    }
}

/// Stands in for an existing gateway+runtime: own storage, own
/// record reads, one central commit publishing changed keys.
struct ForeignRepo {
    state: Mutex<(String, usize)>, // (profile name, lesson count)
    listeners: Arc<Mutex<Vec<(u64, Listener)>>>,
    next_id: AtomicU64,
}

impl ForeignRepo {
    fn new() -> Self {
        ForeignRepo {
            state: Mutex::new(("Amina".to_string(), 3)),
            listeners: Arc::new(Mutex::new(Vec::new())),
            next_id: AtomicU64::new(1),
        }
    }

    // Existing synchronous read facade (cf. a sync read port).
    fn read_profile_name(&self) -> Result<Option<String>, String> {
        Ok(Some(self.state.lock().unwrap().0.clone()))
    }

    fn read_lesson_count(&self) -> Result<Option<usize>, String> {
        Ok(Some(self.state.lock().unwrap().1))
    }

    fn subscribe_commits(
        &self,
        listener: impl Fn(&ForeignCommit) + Send + Sync + 'static,
    ) -> ForeignSub {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        self.listeners.lock().unwrap().push((id, Arc::new(listener)));
        ForeignSub {
            listeners: self.listeners.clone(),
            id,
        }
    }

    // The central commit: write first, publish after success.
    fn commit_profile(&self, name: &str) {
        self.state.lock().unwrap().0 = name.to_string();
        self.publish(vec![Section::Profile]);
    }

    fn commit_lessons(&self, count: usize) {
        self.state.lock().unwrap().1 = count;
        self.publish(vec![Section::Lessons]);
    }

    fn publish(&self, keys: Vec<Section>) {
        let commit = ForeignCommit { keys };
        for (_, listener) in self.listeners.lock().unwrap().iter() {
            listener(&commit);
        }
    }
}

/// The whole adaptation surface: translate foreign commits to
/// `ChangeSet<Section>` (own revision counter, cloned keys).
struct ForeignSource {
    repo: Arc<ForeignRepo>,
}

impl ChangeSource<Section> for ForeignSource {
    type Subscription = ForeignSub;

    fn subscribe_changes(
        &self,
        listener: impl Fn(&ChangeSet<Section>) + Send + Sync + 'static,
    ) -> ForeignSub {
        let revision = Arc::new(AtomicU64::new(0));
        self.repo.subscribe_commits(move |commit| {
            let rev = revision.fetch_add(1, Ordering::SeqCst) + 1;
            listener(&ChangeSet {
                revision: rev,
                keys: commit.keys.clone(),
            });
        })
    }
}

struct ProfileNameQuery;

impl Query<ForeignRepo, Section> for ProfileNameQuery {
    type Output = String;

    fn dependencies(&self) -> Vec<Section> {
        vec![Section::Profile]
    }

    fn execute(&self, repo: &ForeignRepo) -> Result<Option<String>, String> {
        repo.read_profile_name()
    }
}

struct LessonCountQuery;

impl Query<ForeignRepo, Section> for LessonCountQuery {
    type Output = usize;

    fn dependencies(&self) -> Vec<Section> {
        vec![Section::Lessons]
    }

    fn execute(&self, repo: &ForeignRepo) -> Result<Option<usize>, String> {
        repo.read_lesson_count()
    }
}

#[test]
fn queries_layer_plugs_into_existing_repository_and_commit_bus() {
    let repo = Arc::new(ForeignRepo::new());
    let source = ForeignSource { repo: repo.clone() };
    let manager = QueryManager::new_with_source(repo.clone(), &source);

    let profile = manager.observe(ProfileNameQuery);
    let lessons = manager.observe(LessonCountQuery);
    manager.load_initial();

    assert_eq!(profile.snapshot().status, Status::Ready);
    assert_eq!(profile.snapshot().data.as_deref(), Some("Amina"));

    let profile_log: Arc<Mutex<Vec<Option<String>>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = profile_log.clone();
    let _sub = profile.subscribe(move |s| sink.lock().unwrap().push(s.data.clone()));

    // Existing commit path drives the query — no sample Repository,
    // no sample Store, no changes to the foreign repo's writes.
    repo.commit_profile("Bello");
    assert_eq!(
        *profile_log.lock().unwrap(),
        vec![Some("Amina".to_string()), Some("Bello".to_string())]
    );

    // Lessons commit does not touch the profile query; execute()
    // reads the same definitions one-off.
    repo.commit_lessons(5);
    assert_eq!(profile_log.lock().unwrap().len(), 2);
    assert_eq!(manager.execute(LessonCountQuery).unwrap(), Some(5));
    assert_eq!(manager.execute(ProfileNameQuery).unwrap().unwrap(), "Bello");
    assert_eq!(lessons.snapshot().data, Some(5));
}
