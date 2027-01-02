//! One explicit local operation. A slot stays occupied until the thread exits.
//! Callers can request cancellation, but only the installer knows if it committed.
use obdium::{
    vin::{
        install_vpic_if_missing, lookup_vehicle_profile, VehicleProfile, VpicInstallError,
        VpicLookupError,
    },
    RuntimePaths,
};
use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
};

pub(super) enum Reply {
    Lookup(Result<(String, Box<VehicleProfile>), VpicLookupError>),
    Install(Result<(), VpicInstallError>),
    Interrupted,
}

struct Job {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<Reply>,
}

impl Job {
    fn finish(self) -> Reply {
        let reply = self.handle.join().unwrap_or(Reply::Interrupted);
        match reply {
            Reply::Lookup(_) if self.stop.load(Ordering::Acquire) => {
                Reply::Lookup(Err(VpicLookupError::Cancelled))
            }
            other => other,
        }
    }

    fn cancel(&self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub(super) struct Task {
    job: Option<Job>,
    // Set only by a matching, completed lookup. Never trust a visible button.
    installation_offered: bool,
}

impl Task {
    pub(super) fn offered(&self) -> bool {
        self.installation_offered
    }

    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub(super) fn cancel(&mut self) {
        self.installation_offered = false;
        if let Some(job) = &self.job {
            job.cancel();
        }
    }

    pub(super) fn lookup(&mut self, paths: RuntimePaths, vin: String) -> io::Result<()> {
        self.start(move |stop| {
            Reply::Lookup(
                lookup_vehicle_profile(&paths, &vin, stop).map(|profile| (vin, Box::new(profile))),
            )
        })
    }

    pub(super) fn confirm(&mut self, paths: RuntimePaths) -> io::Result<()> {
        if !self.offered() {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        self.start(move |stop| {
            Reply::Install(install_vpic_if_missing(
                &paths,
                &crate::catalogue_space::available_bytes,
                stop,
            ))
        })
    }

    fn start(
        &mut self,
        operation: impl FnOnce(&dyn Fn() -> bool) -> Reply + Send + 'static,
    ) -> io::Result<()> {
        if self.busy() {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        self.installation_offered = false;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let handle = thread::Builder::new()
            .name("local-catalogue".into())
            .spawn(move || operation(&|| flag.load(Ordering::Acquire)))?;
        self.job = Some(Job { stop, handle });
        Ok(())
    }

    pub(super) fn poll(&mut self) -> Option<Reply> {
        if !self.job.as_ref()?.handle.is_finished() {
            return None;
        }
        self.finish()
    }

    fn finish(&mut self) -> Option<Reply> {
        let reply = self.job.take()?.finish();
        self.installation_offered =
            matches!(reply, Reply::Lookup(Err(VpicLookupError::NotInstalled)));
        Some(reply)
    }

    pub(super) fn shutdown(&mut self) {
        self.cancel();
        if let Some(job) = self.job.take() {
            job.finish();
        }
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests;
