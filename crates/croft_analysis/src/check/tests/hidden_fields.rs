//! Names an adapter operation binds can't share a name with one of the
//! adapter's fields its body reads and changes, since the name would hide
//! the field.

use super::assert_error;

#[test]
fn rejects_an_adapter_operation_parameter_named_like_a_field() {
    let source = "module shipping\n\
                  @export\n@port\nfn add(count: Int): Int \n\
                  \nmodule counter\n\nlet mut \
                      count: Int = 0\n\
                      \n@adapter(shipping.add)\nfn add(count: Unknown) = {\ncount = count + count\ncount\n}\n\
                  ";

    assert_error(
        source,
        "`Counter` has a field named `count`, so in this operation `count` would mean the \
         parameter and the field couldn't be read: give the parameter a different name",
    );
}

#[test]
fn rejects_an_adapter_loop_counter_named_like_a_field() {
    let source = "module shipping\n\
                  @export\n@port\nfn add(more: Int): Int \n\
                  \nmodule counter\n\nlet mut \
                      count: Int = 0\n\
                      \n@adapter(shipping.add)\nfn add(more: Unknown) = {\n\
                          loop (let count where Range(0, 9)) {\ndebug(count + more)\n}\n\
                          count\n}\n\
                  ";

    assert_error(
        source,
        "`Counter` has a field named `count`, so in this operation `count` would mean the loop \
         counter and the field couldn't be read: give the loop counter a different name",
    );
}
