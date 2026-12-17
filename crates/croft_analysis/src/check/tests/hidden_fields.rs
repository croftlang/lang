//! Names a command or adapter operation binds can't share a name with one of
//! the fields its body reads and changes, since the name would hide the field.

use super::{assert_error, errors};

/// A manifest with `command` beside its factory.
fn shipping(command: &str) -> String {
    format!(
        "context Shipping {{\n\
         identity ManifestId for Manifest: Int\n\
         aggregate Manifest {{\n\
             id: ManifestId\n\
             containers: Int\n\
             error Full\n\
             factory Open(id: ManifestId, containers: Int) = Manifest {{ id, containers }}\n\
             {command}\n\
         }}\n}}"
    )
}

#[test]
fn rejects_a_command_parameter_named_like_a_field() {
    let command =
        "command Load(containers: Int) = {\n set containers = containers + containers\n }";

    assert_error(
        &shipping(command),
        "`Manifest` has a field named `containers`, so in this command `containers` would mean \
         the parameter and the field couldn't be read: give the parameter a different name",
    );
}

#[test]
fn rejects_a_command_parameter_named_like_the_identity_field() {
    let command =
        "command Load(id: Int, more: Int) = {\n set containers = containers + more + id\n }";

    assert_error(
        &shipping(command),
        "`Manifest` has a field named `id`, so in this command `id` would mean the parameter \
         and the field couldn't be read: give the parameter a different name",
    );
}

#[test]
fn accepts_a_factory_parameter_named_like_a_field() {
    let command = "command Load(more: Int) = {\n set containers = containers + more\n }";

    assert_eq!(errors(&shipping(command)), Vec::<String>::new());
}

#[test]
fn rejects_names_a_command_body_binds_like_a_field() {
    let let_line =
        "command Load(more: Int) = {\n let containers = more\n set containers = containers\n }";

    assert_error(
        &shipping(let_line),
        "`Manifest` has a field named `containers`, so in this command `containers` would mean \
         the `let` and the field couldn't be read: give the `let` a different name",
    );

    let lambda = "command Load(more: List<Int>) = {\n \
                  set containers = more.fold(0, (containers, item) -> containers + item)\n }";

    assert_error(
        &shipping(lambda),
        "`Manifest` has a field named `containers`, so in this command `containers` would mean \
         the lambda's parameter and the field couldn't be read: give the lambda's parameter a \
         different name",
    );

    let arm = "command Load(more: Option<Int>) = {\n \
               set containers = match more {\n Some(containers) -> containers\n None -> 0\n }\n }";

    assert_error(
        &shipping(arm),
        "`Manifest` has a field named `containers`, so in this command `containers` would mean \
         the name in the pattern and the field couldn't be read: give the name in the pattern a \
         different name",
    );
}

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
