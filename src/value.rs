use std::str::FromStr;

trait To {
    fn to<T: FromStr>(&self) -> Result<T, T::Err>;
}
#[derive(Clone, Debug, Default, PartialEq)]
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
    let mut v = Value {
        string: "26.087".to_string(),
    };
    println!("{:?}", v.to::<f64>());
    let r = Value {
        string: "1".to_string(),
    };
    println!(
        "v + r = {}",
        v.to::<f64>().unwrap() + r.to::<i64>().unwrap() as f64
    );
}
