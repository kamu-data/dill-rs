use quote::ToTokens;

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

pub(crate) enum InjectionType {
    Catalog,
    CatalogRef,
    CatalogWeakRef,
    PhantomData,
    Arc { inner: syn::Type },
    Reference { inner: syn::Type },
    Option { element: Box<InjectionType> },
    Vec { item: Box<InjectionType> },
    Lazy { element: Box<InjectionType> },
    Value { typ: syn::Type },
}

pub(crate) fn deduce_injection_type(typ: &syn::Type) -> InjectionType {
    if is_catalog(typ) {
        InjectionType::Catalog
    } else if is_catalog_ref(typ) {
        InjectionType::CatalogRef
    } else if is_catalog_weak_ref(typ) {
        InjectionType::CatalogWeakRef
    } else if is_phantom_data(typ) {
        InjectionType::PhantomData
    } else if let Some(inner) = strip_reference(typ) {
        InjectionType::Reference { inner }
    } else if let Some(inner) = get_arc_element_type(typ) {
        InjectionType::Arc { inner }
    } else if let Some(elem_typ) = get_option_element_type(typ) {
        InjectionType::Option {
            element: Box::new(deduce_injection_type(&elem_typ)),
        }
    } else if let Some(elem_typ) = get_vec_item_type(typ) {
        InjectionType::Vec {
            item: Box::new(deduce_injection_type(&elem_typ)),
        }
    } else if let Some(elem_typ) = get_lazy_element_type(typ) {
        InjectionType::Lazy {
            element: Box::new(deduce_injection_type(&elem_typ)),
        }
    } else {
        InjectionType::Value { typ: typ.clone() }
    }
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

fn last_path_segment(typ: &syn::Type) -> Option<&syn::PathSegment> {
    let syn::Type::Path(typepath) = typ else {
        return None;
    };

    if typepath.qself.is_some() {
        return None;
    }

    typepath.path.segments.last()
}

pub(crate) fn is_catalog(typ: &syn::Type) -> bool {
    last_path_segment(typ).is_some_and(|s| s.ident == "Catalog")
}

pub(crate) fn is_catalog_ref(typ: &syn::Type) -> bool {
    match typ {
        syn::Type::Reference(r) => is_catalog(r.elem.as_ref()),
        _ => false,
    }
}

pub(crate) fn is_catalog_weak_ref(typ: &syn::Type) -> bool {
    last_path_segment(typ).is_some_and(|s| s.ident == "CatalogWeakRef")
}

/// `PhantomData` is not injected - it's always provided as a unit value
pub(crate) fn is_phantom_data(typ: &syn::Type) -> bool {
    last_path_segment(typ).is_some_and(|s| s.ident == "PhantomData")
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

pub(crate) fn strip_reference(typ: &syn::Type) -> Option<syn::Type> {
    match typ {
        syn::Type::Reference(r) => Some(r.elem.as_ref().clone()),
        _ => None,
    }
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

/// For types like `Wrapper<T>` returns `T` if `Wrapper` matches the provided
/// name. Non-path types (tuples, arrays, etc.) never match.
fn get_wrapped_type(typ: &syn::Type, wrapper: &str) -> Option<syn::Type> {
    let segment = last_path_segment(typ)?;

    if segment.ident != wrapper {
        return None;
    }

    let syn::PathArguments::AngleBracketed(args) = &segment.arguments else {
        return None;
    };

    Some(syn::parse2(args.args.to_token_stream()).unwrap())
}

pub(crate) fn get_arc_element_type(typ: &syn::Type) -> Option<syn::Type> {
    get_wrapped_type(typ, "Arc")
}

pub(crate) fn get_option_element_type(typ: &syn::Type) -> Option<syn::Type> {
    get_wrapped_type(typ, "Option")
}

pub(crate) fn get_lazy_element_type(typ: &syn::Type) -> Option<syn::Type> {
    get_wrapped_type(typ, "Lazy")
}

pub(crate) fn get_vec_item_type(typ: &syn::Type) -> Option<syn::Type> {
    get_wrapped_type(typ, "Vec")
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////
