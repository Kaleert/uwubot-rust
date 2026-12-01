#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub enum Registration {
    Name,
    Age,
    Completed,
}
