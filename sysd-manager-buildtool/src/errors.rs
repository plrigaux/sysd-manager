use std::string::FromUtf8Error;

#[derive(Debug)]
pub enum ToolError {
    IoError(std::io::Error),
    FileNotFound,
    Utf8Error(FromUtf8Error),
    NoOption,
    CargoNotFound,
    Custom(&'static str),
    CustomStr(String),
}

impl From<std::io::Error> for ToolError {
    fn from(value: std::io::Error) -> Self {
        Self::IoError(value)
    }
}

impl From<FromUtf8Error> for ToolError {
    fn from(value: FromUtf8Error) -> Self {
        Self::Utf8Error(value)
    }
}

impl From<usize> for ToolError {
    fn from(value: usize) -> Self {
        Self::CustomStr(value.to_string())
    }
}
