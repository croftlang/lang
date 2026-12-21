//! Names an adapter operation binds can't share a name with one of the
//! adapter's fields its body reads and changes, since the name would hide
//! the field.

use super::assert_error;

#[test]
fn rejects_an_adapter_operation_parameter_named_like_a_field() {
    let source = "context Shipping {\n\
                  port Tally { fn add(count: Int): Int }\n\
                  adapter Counter for Tally {\n\
                      count: Int = 0\n\
                      fn add(count) = {\n set count = count + count\n count\n }\n\
                  }\n}";

    assert_error(
        source,
        "`Counter` has a field named `count`, so in this operation `count` would mean the \
         parameter and the field couldn't be read: give the parameter a different name",
    );
}

#[test]
fn rejects_an_adapter_loop_counter_named_like_a_field() {
    let source = "context Shipping {\n\
                  port Tally { fn add(more: Int): Int }\n\
                  adapter Counter for Tally {\n\
                      count: Int = 0\n\
                      fn add(more) = {\n\
                          loop (let count where Range(0, 9)) {\n debug(count + more)\n }\n\
                          count\n }\n\
                  }\n}";

    assert_error(
        source,
        "`Counter` has a field named `count`, so in this operation `count` would mean the loop \
         counter and the field couldn't be read: give the loop counter a different name",
    );
}
