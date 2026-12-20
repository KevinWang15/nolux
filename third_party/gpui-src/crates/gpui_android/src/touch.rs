//! Android reuses pointer indices and IDs. A GPUI contact ID lives for one gesture.
use gpui::{TouchEvent, TouchId, TouchPhase, point, px};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Contacts {
    next: u64,
    active: HashMap<i32, TouchEvent>,
}

impl Contacts {
    pub fn update(
        &mut self,
        pointer: i32,
        phase: TouchPhase,
        x: f32,
        y: f32,
        scale: f32,
    ) -> Option<TouchEvent> {
        let id = match phase {
            TouchPhase::Started => {
                self.next += 1;
                TouchId(self.next)
            }
            _ => self.active.get(&pointer)?.id,
        };
        let event = TouchEvent {
            id,
            phase,
            position: point(px(x / scale), px(y / scale)),
            predicted_position: None,
            force: None,
        };
        if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            self.active.remove(&pointer);
        } else {
            self.active.insert(pointer, event.clone());
        }
        Some(event)
    }

    pub fn cancel(&mut self) -> impl Iterator<Item = TouchEvent> + '_ {
        self.active.drain().map(|(_, event)| TouchEvent {
            phase: TouchPhase::Cancelled,
            ..event
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TouchPhase::*;

    #[test]
    fn changes_in_pointer_order_preserve_identity_and_density() {
        let mut contacts = Contacts::default();
        let first = contacts.update(7, Started, 50., 80., 2.).unwrap();
        assert_eq!(first.position, point(px(25.), px(40.)));
        let second = contacts.update(2, Started, 40., 20., 2.).unwrap();
        assert_ne!(first.id, second.id);
        assert_eq!(contacts.update(7, Ended, 0., 0., 2.).unwrap().id, first.id);
        assert_eq!(contacts.update(2, Moved, 0., 0., 2.).unwrap().id, second.id);
        assert_ne!(
            contacts.update(7, Started, 0., 0., 2.).unwrap().id,
            first.id
        );
    }

    #[test]
    fn a_replaced_surface_cancels_every_contact() {
        let mut contacts = Contacts::default();
        for p in [2, 5] {
            contacts.update(p, Started, 0., 0., 1.);
        }
        let cancelled = contacts.cancel().collect::<Vec<_>>();
        assert_eq!(cancelled.len(), 2);
        assert!(cancelled.iter().all(|event| event.phase == Cancelled));
        assert!(contacts.update(2, Moved, 0., 0., 1.).is_none());
        assert!(contacts.update(5, Ended, 0., 0., 1.).is_none());
    }
}
