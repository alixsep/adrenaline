use serde::{Deserialize, Serialize};

use super::track::TrackId;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

/// Shuffle and repeat as one choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    AsListed,
    Shuffled,
    RepeatAll,
    RepeatOne,
}

impl Order {
    pub fn next(self) -> Self {
        match self {
            Self::AsListed => Self::Shuffled,
            Self::Shuffled => Self::RepeatAll,
            Self::RepeatAll => Self::RepeatOne,
            Self::RepeatOne => Self::AsListed,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    track: TrackId,
    unshuffled_index: usize,
}

#[derive(Debug, Default)]
pub struct Queue {
    entries: Vec<Entry>,
    position: Option<usize>,
    shuffled: bool,
    repeat: Repeat,
}

impl Queue {
    pub fn replace(&mut self, tracks: &[TrackId], start: Option<usize>) {
        self.entries = tracks
            .iter()
            .enumerate()
            .map(|(unshuffled_index, &track)| Entry {
                track,
                unshuffled_index,
            })
            .collect();
        self.position = start.filter(|&index| index < tracks.len());
        if self.shuffled {
            self.shuffle_around_current();
        }
        if self.position.is_none() && !self.entries.is_empty() {
            self.position = Some(0);
        }
    }

    pub fn saved(&self) -> impl Iterator<Item = (TrackId, usize)> + '_ {
        self.entries
            .iter()
            .map(|entry| (entry.track, entry.unshuffled_index))
    }

    pub fn restore(&mut self, entries: Vec<(TrackId, usize)>, position: usize, shuffled: bool) {
        self.entries = entries
            .into_iter()
            .map(|(track, unshuffled_index)| Entry {
                track,
                unshuffled_index,
            })
            .collect();
        self.shuffled = shuffled;
        self.position = (position < self.entries.len()).then_some(position);
        self.renumber();
    }

    pub fn first_upcoming(&self) -> usize {
        self.position.map_or(0, |position| position + 1)
    }

    pub fn clear_upcoming(&mut self) {
        self.entries.truncate(self.first_upcoming());
        self.renumber();
    }

    pub fn append(&mut self, tracks: &[TrackId]) {
        self.insert(self.entries.len(), tracks);
    }

    pub fn insert(&mut self, at: usize, tracks: &[TrackId]) {
        let at = at.min(self.entries.len());
        let offset = self.entries.len();
        let added = tracks.iter().enumerate().map(|(index, &track)| Entry {
            track,
            unshuffled_index: offset + index,
        });
        self.entries.splice(at..at, added);
        if self.position.is_none() && !self.entries.is_empty() {
            self.position = Some(0);
        }
        self.renumber();
    }

    pub fn remove(&mut self, index: usize) {
        if index >= self.entries.len() {
            return;
        }
        self.entries.remove(index);
        self.position = match self.position {
            _ if self.entries.is_empty() => None,
            Some(position) if index < position => Some(position - 1),
            Some(position) => Some(position.min(self.entries.len() - 1)),
            None => None,
        };
        self.renumber();
    }

    pub fn move_entry(&mut self, from: usize, to: usize) {
        if from == to || from >= self.entries.len() || to >= self.entries.len() {
            return;
        }
        let entry = self.entries.remove(from);
        self.entries.insert(to, entry);
        self.position = self.position.map(|position| match position {
            p if p == from => to,
            p if from < p && p <= to => p - 1,
            p if to <= p && p < from => p + 1,
            p => p,
        });
        self.renumber();
    }

    /// The current song stays, since it may still be playing.
    pub fn drop_unknown(&mut self, is_known: impl Fn(TrackId) -> bool) {
        let current = self.position;
        let mut index = 0;
        let mut dropped_before_current = 0;
        self.entries.retain(|entry| {
            let stays = current == Some(index) || is_known(entry.track);
            dropped_before_current += usize::from(!stays && Some(index) < current);
            index += 1;
            stays
        });
        self.position = current.map(|position| position - dropped_before_current);
        self.renumber();
    }

    /// The song after the current one becomes current when that one goes too.
    pub fn remove_all(&mut self, tracks: &[TrackId]) {
        let stays = |entry: &Entry| !tracks.contains(&entry.track);
        let before = |position: usize| {
            let earlier = self.entries[..position].iter();
            earlier.filter(|entry| stays(entry)).count()
        };
        let position = self.position.map(before);
        self.entries.retain(stays);
        self.position = position.filter(|&position| position < self.entries.len());
        self.renumber();
    }

    pub fn drop_following(&mut self) {
        if let Some(index) = self.following_index() {
            self.remove(index);
        }
    }

    pub fn jump_to(&mut self, index: usize) -> Option<TrackId> {
        if index < self.entries.len() {
            self.position = Some(index);
        }
        self.current()
    }

    pub fn skip_forward(&mut self) -> Option<TrackId> {
        let next = self.following_index()?;
        self.jump_to(next)
    }

    pub fn skip_backward(&mut self) -> Option<TrackId> {
        let previous = match self.position? {
            0 if self.repeat == Repeat::Off => return None,
            0 => self.entries.len() - 1,
            position => position - 1,
        };
        self.jump_to(previous)
    }

    pub fn advance_after_finish(&mut self) -> Option<TrackId> {
        match self.repeat {
            Repeat::One => self.current(),
            _ => self.skip_forward(),
        }
    }

    pub fn upcoming_after_finish(&self) -> Option<TrackId> {
        match self.repeat {
            Repeat::One => self.current(),
            _ => self
                .following_index()
                .map(|index| self.entries[index].track),
        }
    }

    fn following_index(&self) -> Option<usize> {
        let next = self.position? + 1;
        match next < self.entries.len() {
            true => Some(next),
            false if self.repeat == Repeat::Off => None,
            false => Some(0),
        }
    }

    pub fn set_shuffled(&mut self, shuffled: bool) {
        if self.shuffled == shuffled {
            return;
        }
        self.shuffled = shuffled;
        if shuffled {
            self.shuffle_around_current();
        } else {
            self.restore_order();
        }
    }

    fn shuffle_around_current(&mut self) {
        fastrand::shuffle(&mut self.entries);
        if let Some(position) = self.position {
            if let Some(current) = self
                .entries
                .iter()
                .position(|e| e.unshuffled_index == position)
            {
                self.entries.swap(0, current);
            }
            self.position = Some(0);
        }
    }

    fn restore_order(&mut self) {
        let current = self
            .position
            .map(|position| self.entries[position].unshuffled_index);
        self.entries.sort_by_key(|entry| entry.unshuffled_index);
        self.position = current.and_then(|index| {
            self.entries
                .iter()
                .position(|entry| entry.unshuffled_index == index)
        });
    }

    fn renumber(&mut self) {
        if !self.shuffled {
            for (index, entry) in self.entries.iter_mut().enumerate() {
                entry.unshuffled_index = index;
            }
            return;
        }
        let mut by_origin: Vec<usize> = (0..self.entries.len()).collect();
        by_origin.sort_by_key(|&index| self.entries[index].unshuffled_index);
        for (rank, index) in by_origin.into_iter().enumerate() {
            self.entries[index].unshuffled_index = rank;
        }
    }

    pub fn set_repeat(&mut self, repeat: Repeat) {
        self.repeat = repeat;
    }

    pub fn order(&self) -> Order {
        match (self.repeat, self.shuffled) {
            (Repeat::One, _) => Order::RepeatOne,
            (_, true) => Order::Shuffled,
            (Repeat::All, false) => Order::RepeatAll,
            (Repeat::Off, false) => Order::AsListed,
        }
    }

    pub fn set_order(&mut self, order: Order) {
        self.set_shuffled(order == Order::Shuffled);
        self.repeat = match order {
            Order::AsListed | Order::Shuffled => Repeat::Off,
            Order::RepeatAll => Repeat::All,
            Order::RepeatOne => Repeat::One,
        };
    }

    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    pub fn is_shuffled(&self) -> bool {
        self.shuffled
    }

    pub fn position(&self) -> Option<usize> {
        self.position
    }

    pub fn current(&self) -> Option<TrackId> {
        self.position.map(|position| self.entries[position].track)
    }

    pub fn tracks(&self) -> impl ExactSizeIterator<Item = TrackId> + '_ {
        self.entries.iter().map(|entry| entry.track)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue_of(tracks: &[TrackId], start: usize) -> Queue {
        let mut queue = Queue::default();
        queue.replace(tracks, Some(start));
        queue
    }

    #[test]
    fn removing_the_current_song_moves_on_to_the_next_that_stays() {
        let mut queue = queue_of(&[1, 2, 3, 4, 5], 2);
        queue.remove_all(&[1, 3, 4]);
        assert_eq!(queue.current(), Some(5));
        assert_eq!(queue.tracks().collect::<Vec<_>>(), [2, 5]);
        queue.remove_all(&[5]);
        assert_eq!(queue.current(), None);
    }

    #[test]
    fn shuffle_keeps_the_current_track_and_unshuffle_restores_order() {
        let tracks: Vec<TrackId> = (1..=50).collect();
        let mut queue = queue_of(&tracks, 20);
        queue.set_shuffled(true);
        assert_eq!(queue.current(), Some(21));
        assert_eq!(queue.position(), Some(0));

        queue.skip_forward();
        let playing = queue.current();
        queue.set_shuffled(false);
        assert_eq!(queue.tracks().collect::<Vec<_>>(), tracks);
        assert_eq!(queue.current(), playing);
    }

    #[test]
    fn a_restored_shuffled_queue_can_still_be_unshuffled() {
        let tracks: Vec<TrackId> = (1..=50).collect();
        let mut queue = queue_of(&tracks, 20);
        queue.set_shuffled(true);
        queue.skip_forward();
        let saved: Vec<_> = queue.saved().collect();

        let mut restored = Queue::default();
        restored.restore(saved, 1, true);
        assert_eq!(restored.current(), queue.current());
        restored.set_shuffled(false);
        assert_eq!(restored.tracks().collect::<Vec<_>>(), tracks);
        assert_eq!(restored.current(), queue.current());
    }

    #[test]
    fn edits_while_shuffled_survive_unshuffling() {
        let mut queue = queue_of(&[1, 2, 3, 4], 0);
        queue.set_shuffled(true);
        queue.remove(2);
        queue.insert(1, &[9]);
        queue.set_shuffled(false);
        assert_eq!(queue.tracks().len(), 4);
        assert_eq!(queue.tracks().last(), Some(9));
        assert_eq!(queue.current(), Some(1));
    }

    #[test]
    fn editing_around_the_current_track_keeps_it_current() {
        let mut queue = queue_of(&[1, 2, 3, 4], 2);
        queue.remove(0);
        assert_eq!(queue.current(), Some(3));
        queue.move_entry(2, 0);
        assert_eq!(queue.current(), Some(3));
        queue.move_entry(2, 0);
        assert_eq!(queue.tracks().collect::<Vec<_>>(), [3, 4, 2]);
        assert_eq!(queue.current(), Some(3));
    }

    #[test]
    fn songs_that_left_the_library_leave_the_queue_except_the_current_one() {
        let mut queue = queue_of(&[1, 2, 3, 4, 5], 2);
        queue.drop_unknown(|track| track == 2 || track == 5);
        assert_eq!(queue.tracks().collect::<Vec<_>>(), [2, 3, 5]);
        assert_eq!(queue.current(), Some(3));
    }

    #[test]
    fn upcoming_songs_can_be_cleared_and_refilled() {
        let mut queue = queue_of(&[1, 2, 3], 1);
        queue.clear_upcoming();
        assert_eq!(queue.tracks().collect::<Vec<_>>(), [1, 2]);
        queue.insert(2, &[5, 6]);
        assert_eq!(queue.skip_forward(), Some(5));

        let mut empty = Queue::default();
        empty.append(&[7]);
        assert_eq!(empty.current(), Some(7));
    }

    #[test]
    fn repeat_decides_what_follows_the_last_track() {
        let mut queue = queue_of(&[1, 2], 1);
        assert_eq!(queue.upcoming_after_finish(), None);
        queue.set_repeat(Repeat::All);
        assert_eq!(queue.upcoming_after_finish(), Some(1));
        queue.set_repeat(Repeat::One);
        assert_eq!(queue.advance_after_finish(), Some(2));
        assert_eq!(queue.skip_forward(), Some(1));
    }

    #[test]
    fn one_button_goes_through_every_order_and_back() {
        let mut queue = queue_of(&[1, 2, 3], 0);
        let mut seen = Vec::new();
        for _ in 0..4 {
            queue.set_order(queue.order().next());
            seen.push((queue.is_shuffled(), queue.repeat()));
        }
        let (off, all, one) = (Repeat::Off, Repeat::All, Repeat::One);
        assert_eq!(
            seen,
            [(true, off), (false, all), (false, one), (false, off)]
        );
    }
}
