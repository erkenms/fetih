//! What an item's number says about it, while items still go by the client's numbers.

pub fn is_arrow(id: u32) -> bool {
    id / 10_000 == 105
}

pub fn is_bow(id: u32) -> bool {
    id / 1000 == 500
}
