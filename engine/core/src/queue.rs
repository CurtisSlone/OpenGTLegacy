//! The queue of a tick: events (what happened; Observer). Everyone pushes during a tick; the game drains them at
//! fixed steps, in the order pushed.

/// What happened this tick. Observers read every event in order when the game drains the queue.
#[derive(Clone, Debug, PartialEq)]
pub struct Events<E> {
    items: Vec<E>,
}

/// Reads events (Observer).
pub trait Observer<E> {
    fn observe(&mut self, event: &E);
}

impl<E> Default for Events<E> {
    fn default() -> Self {
        Events { items: Vec::new() }
    }
}

impl<E> Events<E> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, e: E) {
        self.items.push(e);
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The events pushed so far, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &E> {
        self.items.iter()
    }

    /// Hands every event to every observer (event by event, observers in the order given), then empties the queue.
    pub fn notify(&mut self, observers: &mut [&mut dyn Observer<E>]) {
        for e in &self.items {
            for o in observers.iter_mut() {
                o.observe(e);
            }
        }
        self.items.clear();
    }

    /// Takes the events out, oldest first.
    pub fn drain(&mut self) -> std::vec::Drain<'_, E> {
        self.items.drain(..)
    }
}

#[cfg(test)]
mod tests;
