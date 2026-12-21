//! Names a function binds can't share a name with one of its module's
//! `let mut` values, which its body reads and changes by plain name, since
//! the name would hide the value.

use super::assert_error;

#[test]
fn rejects_a_parameter_named_like_a_modules_let_mut() {
    let source = "module shipping\n\
                  @export\n@port\nfn add(count: Int): Int \n\
                  \nmodule counter\n\nlet mut \
                      count: Int = 0\n\
                      \n@adapter(shipping.add)\nfn add(count: Int): Int = {\ncount = count + count\ncount\n}\n\
                  ";

    assert_error(
        source,
        "module `counter` has a `let mut` named `count`, so in this function `count` would \
         mean the parameter and the module's `count` couldn't be read: give the parameter a \
         different name",
    );
}

#[test]
fn rejects_a_loop_counter_named_like_a_modules_let_mut() {
    let source = "module shipping\n\
                  @export\n@port\nfn add(more: Int): Int \n\
                  \nmodule counter\n\nlet mut \
                      count: Int = 0\n\
                      \n@adapter(shipping.add)\nfn add(more: Int): Int = {\n\
                          loop (let count where Range(0, 9)) {\ndebug(count + more)\n}\n\
                          count\n}\n\
                  ";

    assert_error(
        source,
        "module `counter` has a `let mut` named `count`, so in this function `count` would \
         mean the loop counter and the module's `count` couldn't be read: give the loop \
         counter a different name",
    );
}
