fn inner(x: u32) -> u32 {
    x + 1
}

fn caller() {
    inner(1);
}

fn wrapper(x: u32) -> u32 {
    inner(x)
}
