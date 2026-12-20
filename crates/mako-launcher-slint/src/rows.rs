//! Puts new rows into a model the window already shows, changing only the rows that differ. Replacing the model
//! makes a `for` in Slint destroy and rebuild every row, which drops a click that lands while it happens and loses
//! hover and focus; updating in place keeps the rows.

use slint::{Model, ModelRc, VecModel};

/// Shows `rows` in `current` when it is a `VecModel`, else hands a new model to `set`.
pub fn update<T: Clone + PartialEq + 'static>(
    current: &ModelRc<T>,
    rows: Vec<T>,
    set: impl FnOnce(ModelRc<T>),
) {
    let Some(model) = current.as_any().downcast_ref::<VecModel<T>>() else {
        set(ModelRc::new(VecModel::from(rows)));
        return;
    };
    let shown = model.row_count();
    for (row, value) in rows.iter().enumerate() {
        if row >= shown {
            model.push(value.clone());
        } else if model.row_data(row).as_ref() != Some(value) {
            model.set_row_data(row, value.clone());
        }
    }
    for row in (rows.len()..shown).rev() {
        model.remove(row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_change_in_place() {
        let model = ModelRc::new(VecModel::from(vec![1, 2, 3]));
        let mut replaced = false;
        update(&model, vec![1, 5], |_| replaced = true);
        assert!(!replaced);
        assert_eq!(model.iter().collect::<Vec<_>>(), [1, 5]);
        update(&model, vec![1, 5, 7, 8], |_| replaced = true);
        assert!(!replaced);
        assert_eq!(model.iter().collect::<Vec<_>>(), [1, 5, 7, 8]);
    }

    #[test]
    fn another_model_is_replaced() {
        let model: ModelRc<i32> = ModelRc::default();
        let mut set = None;
        update(&model, vec![4], |new| set = Some(new));
        assert_eq!(
            set.map(|model| model.iter().collect::<Vec<_>>()),
            Some(vec![4])
        );
    }
}
