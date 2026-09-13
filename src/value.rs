use std::str::FromStr;

trait To {
    fn to<T: FromStr>(&self) -> Result<T, T::Err>;
}
#[derive(Clone, Debug, Default)]
pub struct Value {
    string: String,
}
impl To for Value {
    fn to<T: FromStr>(&self) -> Result<T, T::Err> {
        self.string.parse::<T>()
    }
}

impl Value {
    pub fn new(content: String) -> Self {
        Self { string: content }
    }
}

#[test]
fn test_value() {
    // real value stored by tables.
    let mut v = Value {string: "26.087".to_string()};
    println!("{:?}", v.to::<f64>());
    v = Value { string: "\"V?\"".to_string() };
    println!("{:?}", v.to::<String>());
    v = Value { string: "9.0".to_string() };
    println!("{:?}", v.to::<i64>());
}