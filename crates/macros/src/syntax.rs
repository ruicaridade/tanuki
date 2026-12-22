use syn::{FnArg, GenericArgument, Path, PathArguments, Type};

pub fn last_segment(kind: &Type) -> Option<&syn::PathSegment> {
    match kind {
        Type::Path(path) => path.path.segments.last(),
        Type::Reference(reference) => last_segment(&reference.elem),
        _ => None,
    }
}

pub fn is_named(kind: &Type, name: &str) -> bool {
    last_segment(kind).is_some_and(|segment| segment.ident == name)
}

pub fn wrapped(kind: &Type) -> Option<Type> {
    let PathArguments::AngleBracketed(arguments) = &last_segment(kind)?.arguments else {
        return None;
    };

    arguments.args.iter().find_map(|argument| match argument {
        GenericArgument::Type(found) => Some(found.clone()),
        _ => None,
    })
}

pub fn find_wrapped(kind: &Type, name: &str) -> Option<Type> {
    if is_named(kind, name) {
        return wrapped(kind);
    }

    match kind {
        Type::Path(path) => path
            .path
            .segments
            .iter()
            .find_map(|segment| match &segment.arguments {
                PathArguments::AngleBracketed(arguments) => {
                    arguments.args.iter().find_map(|argument| match argument {
                        GenericArgument::Type(inner) => find_wrapped(inner, name),
                        _ => None,
                    })
                }
                _ => None,
            }),
        Type::Tuple(tuple) => tuple.elems.iter().find_map(|inner| find_wrapped(inner, name)),
        _ => None,
    }
}

pub fn parameters<'a>(inputs: impl Iterator<Item = &'a FnArg>) -> Vec<Type> {
    inputs
        .filter_map(|input| match input {
            FnArg::Typed(typed) => Some((*typed.ty).clone()),
            FnArg::Receiver(_) => None,
        })
        .collect()
}

pub fn path_name(path: &Path) -> String {
    path.segments
        .last()
        .map(|segment| segment.ident.to_string())
        .unwrap_or_default()
}
