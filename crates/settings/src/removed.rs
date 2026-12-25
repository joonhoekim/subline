//! What was taken out of a list, to put back at its place in the list as it is by then.

/// An entry taken out, and what stood before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    pub entry: String,
    before: Vec<String>,
}

impl Removed {
    /// After the nearest of those it came after, first when none of them is in `list`.
    fn place(&self, list: &[String]) -> usize {
        self.before
            .iter()
            .rev()
            .find_map(|b| list.iter().rposition(|e| e == b))
            .map_or(0, |i| i + 1)
    }

    pub fn back_in(&self, list: &[String]) -> Vec<String> {
        let mut list = list.to_vec();
        list.insert(self.place(&list), self.entry.clone());
        list
    }
}

/// What a page took out of its list, oldest first: entries that come back one by one know their
/// places among each other too.
#[derive(Debug, Default)]
pub struct Taken(Vec<Removed>);

impl Taken {
    /// Notes that entry `i` of `list` is being taken out.
    pub fn take(&mut self, list: &[String], i: usize) -> Removed {
        self.0.retain(|gone| !list.contains(&gone.entry));
        let (mut order, mut at) = (list.to_vec(), i);
        for gone in self.0.iter().rev() {
            let place = gone.place(&order);
            order.insert(place, gone.entry.clone());
            if place <= at {
                at += 1;
            }
        }
        let removed = Removed {
            entry: list[i].clone(),
            before: order[..at].to_vec(),
        };
        self.0.push(removed.clone());
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn take(taken: &mut Taken, list: &mut Vec<String>, entry: &str) -> Removed {
        let i = list.iter().position(|e| e == entry).unwrap();
        let removed = taken.take(list, i);
        list.remove(i);
        removed
    }

    #[test]
    fn entries_come_back_to_their_places_in_any_order() {
        let whole = s(&["a", "b", "c", "d"]);
        let orders = [["b", "c"], ["c", "b"], ["a", "b"], ["b", "a"], ["d", "c"]];
        for [first, second] in orders {
            let (mut taken, mut list) = (Taken::default(), whole.clone());
            let one = take(&mut taken, &mut list, first);
            let two = take(&mut taken, &mut list, second);
            assert_eq!(two.back_in(&one.back_in(&list)), whole, "{first} {second}");
            assert_eq!(one.back_in(&two.back_in(&list)), whole, "{second} {first}");
        }
    }

    #[test]
    fn an_entry_comes_back_into_a_list_that_changed() {
        let (mut taken, mut list) = (Taken::default(), s(&["a", "b", "c"]));
        let b = take(&mut taken, &mut list, "b");
        assert_eq!(b.back_in(&s(&["a", "c", "x"])), s(&["a", "b", "c", "x"]));
        assert_eq!(b.back_in(&s(&["c", "a"])), s(&["c", "a", "b"]));
        assert_eq!(b.back_in(&s(&["c"])), s(&["b", "c"]));
        assert_eq!(b.back_in(&[]), s(&["b"]));
    }
}
