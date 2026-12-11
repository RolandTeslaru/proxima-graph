//! One value of an Arrow column as JSON: numbers and booleans as themselves, text as text, dates and timestamps as
//! ISO text, null as null.

use arrow_array::cast::AsArray;
use arrow_array::types::{Float64Type, Int32Type, Int64Type, UInt8Type, UInt16Type};
use arrow_array::{Array, ArrayRef};
use arrow_cast::display::{ArrayFormatter, FormatOptions};
use arrow_schema::DataType;
use serde_json::Value;


/// The value at `row` of `column`.
pub fn json(column: &ArrayRef, row: usize) -> Value {
    if column.is_null(row) {
        return Value::Null;
    }

    match column.data_type() {
        DataType::Int32 => column.as_primitive::<Int32Type>().value(row).into(),
        DataType::Int64 => column.as_primitive::<Int64Type>().value(row).into(),
        DataType::Float64 => column.as_primitive::<Float64Type>().value(row).into(),
        DataType::Boolean => column.as_boolean().value(row).into(),
        DataType::Utf8 => column.as_string::<i32>().value(row).into(),

        DataType::Dictionary(key, _) if **key == DataType::UInt8 => {
            let coded = column.as_dictionary::<UInt8Type>();
            let code = coded.keys().value(row) as usize;

            coded.values().as_string::<i32>().value(code).into()
        }

        DataType::Dictionary(key, _) if **key == DataType::UInt16 => {
            let coded = column.as_dictionary::<UInt16Type>();
            let code = coded.keys().value(row) as usize;

            coded.values().as_string::<i32>().value(code).into()
        }

        // Dates, timestamps and anything else: Arrow's own text for it.
        _ => match ArrayFormatter::try_new(column.as_ref(), &FormatOptions::default()) {
            Ok(formatter) => formatter.value(row).to_string().into(),
            Err(_) => Value::Null,
        },
    }
}
