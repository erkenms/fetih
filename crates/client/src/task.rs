//! Work done beside the game. A browser gives it no thread: there it is done in the second frame
//! that asks for it, so that the first one still shows.

#[cfg(not(target_arch = "wasm32"))]
pub struct Task<T>(Option<std::thread::JoinHandle<T>>);

#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + 'static> Task<T> {
    pub fn new(work: impl FnOnce() -> T + Send + 'static) -> Self {
        Self(Some(std::thread::spawn(work)))
    }

    /// What came of it, once.
    pub fn done(&mut self) -> Option<T> {
        self.0.take_if(|t| t.is_finished()).map(joined)
    }

    pub fn wait(self) -> Option<T> {
        self.0.map(joined)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn joined<T>(thread: std::thread::JoinHandle<T>) -> T {
    thread
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e))
}

#[cfg(target_arch = "wasm32")]
pub struct Task<T> {
    work: Option<Box<dyn FnOnce() -> T>>,
    asked: bool,
}

#[cfg(target_arch = "wasm32")]
impl<T> Task<T> {
    pub fn new(work: impl FnOnce() -> T + 'static) -> Self {
        Self {
            work: Some(Box::new(work)),
            asked: false,
        }
    }

    pub fn done(&mut self) -> Option<T> {
        if !std::mem::replace(&mut self.asked, true) {
            return None;
        }
        self.work.take().map(|work| work())
    }

    pub fn wait(self) -> Option<T> {
        self.work.map(|work| work())
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use std::thread::scope;

/// As the one of `std::thread`, where there are no threads: each thing is done as it is given.
#[cfg(target_arch = "wasm32")]
pub fn scope<T>(work: impl FnOnce(&Scope) -> T) -> T {
    work(&Scope)
}

#[cfg(target_arch = "wasm32")]
pub struct Scope;

#[cfg(target_arch = "wasm32")]
impl Scope {
    pub fn spawn<T>(&self, work: impl FnOnce() -> T) -> Done<T> {
        Done(work())
    }
}

#[cfg(target_arch = "wasm32")]
pub struct Done<T>(T);

#[cfg(target_arch = "wasm32")]
impl<T> Done<T> {
    pub fn join(self) -> Result<T, std::convert::Infallible> {
        Ok(self.0)
    }
}

/// `work` of each number below `count`, in order, all at once where there are threads.
pub fn each<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    scope(|s| {
        let work = &work;
        let all: Vec<_> = (0..count).map(|n| s.spawn(move || work(n))).collect();
        let done = all.into_iter().map(|t| t.join().expect("its work"));
        done.collect()
    })
}
