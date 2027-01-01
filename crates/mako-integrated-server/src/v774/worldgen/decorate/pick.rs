use serde_json::Value;

use super::level::Pos;
use super::number::field;
use super::{Builder, Context, Feature, PlacedId};

/// One of several features, each as likely as the others.
struct Pick(Vec<PlacedId>);

pub fn build(value: &Value, builder: &mut Builder<'_>) -> Result<Box<dyn Feature>, String> {
    let features = field(value, "features")?
        .as_array()
        .ok_or("features is not a list")?
        .iter()
        .map(|feature| builder.placed(feature))
        .collect::<Result<Vec<_>, _>>()?;
    if features.is_empty() {
        return Err("no features to pick from".into());
    }
    Ok(Box::new(Pick(features)))
}

impl Feature for Pick {
    fn place(&self, cx: &mut Context<'_>, at: Pos) -> bool {
        let index = cx.random.next_int(self.0.len() as i32);
        cx.place(self.0[index as usize], at)
    }
}
