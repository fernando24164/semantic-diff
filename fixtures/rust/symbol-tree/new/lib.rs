/// Adds two numbers.
pub fn add(a: u32, b: u32) -> u32 {
    a + b
}

pub struct Config {
    pub retries: u32,
}

pub trait Store {
    fn load(&self) -> String;
    fn save(&self, value: &str) {
        let _ = value;
    }
}

pub struct Db;
impl Db {
    pub fn get(&self) -> u32 {
        42
    }
}

pub mod net {
    /// Connects somewhere.
    pub fn connect() {}
}
