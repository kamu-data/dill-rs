pub mod graphviz;
pub mod plantuml;

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

/// Shortens a fully qualified type name by stripping module paths while
/// preserving generic arguments, so that different instantiations of generic
/// types remain distinguishable, e.g.:
/// - `dyn a::b::Repo<alloc::string::String>` -> `Repo<String>`
/// - `a::Service<dyn a::Repo<i32>>` -> `Service<dyn Repo<i32>>`
pub(crate) fn short_type_name(name: &str) -> String {
    let name = name.strip_prefix("dyn ").unwrap_or(name);

    let mut out = String::with_capacity(name.len());
    // Position in `out` where the current path token starts
    let mut token_start = 0;

    let mut rest = name;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix("::") {
            // Drop the module path segment we've accumulated so far
            out.truncate(token_start);
            rest = r;
            continue;
        }

        let c = rest.chars().next().unwrap();
        out.push(c);
        if !(c.is_alphanumeric() || c == '_') {
            token_start = out.len();
        }
        rest = &rest[c.len_utf8()..];
    }

    out
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[cfg(test)]
mod tests {
    use super::short_type_name;

    #[test]
    fn test_short_type_name() {
        assert_eq!(short_type_name("i32"), "i32");
        assert_eq!(short_type_name("a::b::Foo"), "Foo");
        assert_eq!(short_type_name("dyn a::b::Foo"), "Foo");
        assert_eq!(
            short_type_name("dyn a::Repo<alloc::string::String>"),
            "Repo<String>"
        );
        assert_eq!(
            short_type_name("a::Service<dyn a::Repo<i32>, a::b::C>"),
            "Service<dyn Repo<i32>, C>"
        );
        assert_eq!(
            short_type_name("a::Foo<&'static str, [u8; 4]>"),
            "Foo<&'static str, [u8; 4]>"
        );
    }
}
