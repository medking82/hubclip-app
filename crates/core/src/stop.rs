//! Lets a worker wake from a retry or from blocking socket I/O before joining.
use anyhow::{Result, ensure};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::thread::{self, Thread};
use std::time::Duration;

#[derive(Clone, Default)]
pub(crate) struct Stop(Arc<Inner>);

#[derive(Default)]
struct Inner {
    state: Mutex<State>,
    wake: Condvar,
}

#[derive(Default)]
struct State {
    stopped: bool,
    sockets: Vec<Weak<TcpStream>>,
    children: Vec<Weak<Inner>>,
    threads: Vec<Weak<Thread>>,
}

impl Stop {
    pub(crate) fn is_stopped(&self) -> bool {
        self.0.state.lock().unwrap().stopped
    }

    pub(crate) fn wait(&self, time: Duration) -> bool {
        let Inner { state, wake } = &*self.0;
        wake.wait_timeout_while(state.lock().unwrap(), time, |s| !s.stopped)
            .unwrap()
            .0
            .stopped
    }

    /// Keep the returned handle for as long as cancellation must shut down
    /// this socket, including while its handshake is still in progress.
    pub(crate) fn socket(&self, stream: &TcpStream) -> Result<Arc<TcpStream>> {
        let mut state = self.0.state.lock().unwrap();
        ensure!(!state.stopped, "the settings changed");
        let handle = Arc::new(stream.try_clone()?);
        state.sockets.retain(|s| s.strong_count() != 0);
        state.sockets.push(Arc::downgrade(&handle));
        Ok(handle)
    }

    /// Keep the handle while parking so a stop leaves a wake token even if
    /// it arrives just before the thread parks.
    pub(crate) fn wake_thread(&self) -> Arc<Thread> {
        let current = Arc::new(thread::current());
        let mut state = self.0.state.lock().unwrap();
        if state.stopped {
            current.unpark();
        } else {
            state.threads.retain(|thread| thread.strong_count() != 0);
            state.threads.push(Arc::downgrade(&current));
        }
        current
    }

    /// A connection can end on its own without stopping its listener.
    pub(crate) fn child(&self) -> Self {
        let child = Self::default();
        let mut state = self.0.state.lock().unwrap();
        if state.stopped {
            child.stop();
        } else {
            state.children.retain(|child| child.strong_count() != 0);
            state.children.push(Arc::downgrade(&child.0));
        }
        child
    }

    pub(crate) fn stop(&self) {
        let Inner { state, wake } = &*self.0;
        let mut state = state.lock().unwrap();
        state.stopped = true;
        for socket in state.sockets.drain(..).filter_map(|s| s.upgrade()) {
            let _ = socket.shutdown(Shutdown::Both);
        }
        for child in state.children.drain(..).filter_map(|child| child.upgrade()) {
            Self(child).stop();
        }
        for thread in state
            .threads
            .drain(..)
            .filter_map(|thread| thread.upgrade())
        {
            thread.unpark();
        }
        wake.notify_all();
    }
}
