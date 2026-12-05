use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use hori_engine::CancellationToken;

pub(crate) struct Job {
    pub(crate) cancel: CancellationToken,
    used: AtomicBool,
}

#[derive(Default)]
struct Registry {
    next: i64,
    jobs: HashMap<i64, Arc<Job>>,
}

fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(Registry::default()))
}

pub(crate) fn create() -> Result<i64, String> {
    let mut registry = registry().lock().unwrap_or_else(|e| e.into_inner());
    let id = registry.next.checked_add(1).ok_or("Job IDs exhausted")?;
    registry.next = id;
    registry.jobs.insert(
        id,
        Arc::new(Job {
            cancel: CancellationToken::default(),
            used: AtomicBool::new(false),
        }),
    );
    Ok(id)
}

pub(crate) fn claim(id: i64) -> Result<Arc<Job>, &'static str> {
    let registry = registry().lock().unwrap_or_else(|e| e.into_inner());
    let job = registry.jobs.get(&id).ok_or("invalidHandle")?;
    if job.used.swap(true, Ordering::AcqRel) {
        return Err("jobAlreadyUsed");
    }
    Ok(Arc::clone(job))
}

pub(crate) fn cancel(id: i64) {
    let registry = registry().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(job) = registry.jobs.get(&id) {
        job.cancel.cancel();
    }
}

// Idempotent. Running conversions retain their Arc until they return; stale IDs
// are never reused, and no Java/Android objects live in this registry.
pub(crate) fn release(id: i64) {
    let mut registry = registry().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(job) = registry.jobs.remove(&id) {
        job.cancel.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_before_claim_and_double_release() {
        let id = create().unwrap();
        cancel(id);
        let job = claim(id).unwrap();
        assert!(job.cancel.is_cancelled());
        assert_eq!(claim(id).err(), Some("jobAlreadyUsed"));
        release(id);
        release(id);
        cancel(id);
        assert_eq!(claim(id).err(), Some("invalidHandle"));
        assert_eq!(claim(0).err(), Some("invalidHandle"));
        assert_eq!(claim(-1).err(), Some("invalidHandle"));
    }

    #[test]
    fn release_keeps_inflight_owner_alive_and_ids_are_not_reused() {
        let id = create().unwrap();
        let job = claim(id).unwrap();
        release(id);
        assert!(job.cancel.is_cancelled());
        assert_eq!(Arc::strong_count(&job), 1);
        let next = create().unwrap();
        assert!(next > id);
        release(next);
    }

    #[test]
    fn concurrent_claim_has_one_winner_and_release_is_safe() {
        let id = create().unwrap();
        let threads: Vec<_> = (0..16)
            .map(|_| std::thread::spawn(move || claim(id).is_ok()))
            .collect();
        let winners = threads.into_iter().filter(|t| t.thread().id() != std::thread::current().id())
            .map(|t| usize::from(t.join().unwrap())).sum::<usize>();
        assert_eq!(winners, 1);
        let owner_id = create().unwrap();
        let owner = claim(owner_id).unwrap();
        let worker = std::thread::spawn(move || {
            cancel(owner_id);
            release(owner_id);
        });
        worker.join().unwrap();
        assert!(owner.cancel.is_cancelled());
        release(id);
    }
}
