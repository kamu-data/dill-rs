#![allow(clippy::needless_pass_by_value)]

extern crate proc_macro;

mod types;

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use types::InjectionType;

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

struct ComponentParams {
    vis: syn::Visibility,
    no_new: bool,
}

impl syn::parse::Parse for ComponentParams {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let mut params = ComponentParams {
            vis: syn::Visibility::Inherited,
            no_new: false,
        };

        while !input.is_empty() {
            if input.peek(syn::Token![pub]) {
                params.vis = input.parse()?;
            } else {
                let ident = input.parse::<syn::Ident>()?;
                match ident.to_string().as_str() {
                    "no_new" => params.no_new = true,
                    s => {
                        return Err(syn::Error::new(
                            ident.span(),
                            format!("Unexpected parameter: {s}"),
                        ));
                    }
                }
            }

            if !input.is_empty() {
                input.parse::<syn::Token![,]>()?; // Consume the comma
            }
        }
        Ok(params)
    }
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[proc_macro_attribute]
pub fn component(attr: TokenStream, item: TokenStream) -> TokenStream {
    let params = syn::parse_macro_input!(attr as ComponentParams);

    let ast: syn::Item = syn::parse(item).unwrap();
    match ast {
        syn::Item::Struct(struct_ast) => component_from_struct(params, struct_ast),
        syn::Item::Impl(impl_ast) => component_from_impl(params, impl_ast),
        _ => {
            panic!("The #[component] macro can only be used on struct definition or an impl block")
        }
    }
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[proc_macro_attribute]
pub fn scope(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[proc_macro_attribute]
pub fn interface(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[proc_macro_attribute]
pub fn meta(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

fn component_from_struct(params: ComponentParams, mut ast: syn::ItemStruct) -> TokenStream {
    if let Err(err) = check_generics(&ast.generics) {
        return err.to_compile_error().into();
    }

    let impl_name = &ast.ident;
    let impl_generics = ast.generics.clone();
    let (_, ty_generics, _) = impl_generics.split_for_impl();
    let impl_type: syn::Type = syn::parse2(quote! { #impl_name #ty_generics }).unwrap();

    // Struct literal path, e.g. `Foo::<T>`
    let turbofish = ty_generics.as_turbofish();
    let impl_ctor_path = quote! { #impl_name #turbofish };

    let args: Vec<_> = ast
        .fields
        .iter_mut()
        .map(|f| {
            (
                f.ident.clone().unwrap(),
                f.ty.clone(),
                extract_attr_explicit(&mut f.attrs),
            )
        })
        .collect();

    let scope_type =
        get_scope(&ast.attrs).unwrap_or_else(|| syn::parse_str("::dill::Transient").unwrap());

    let interfaces = get_interfaces(&ast.attrs);
    let meta = get_meta(&ast.attrs);

    let mut stream: TokenStream = quote! { #ast }.into();

    if !params.no_new {
        stream.extend(implement_new(&impl_type, &impl_generics, &args));
    }

    // Note: we always construct the struct via a literal (even when `new()` is
    // generated) as it is equivalent and lets us skip `PhantomData` fields
    let builder: TokenStream = implement_builder(
        &ast.vis,
        &impl_type,
        &impl_generics,
        scope_type,
        interfaces,
        meta,
        args,
        Some(impl_ctor_path),
    );

    stream.extend(builder);
    stream
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

fn component_from_impl(params: ComponentParams, mut ast: syn::ItemImpl) -> TokenStream {
    if let Err(err) = check_generics(&ast.generics) {
        return err.to_compile_error().into();
    }

    let impl_generics = ast.generics.clone();
    let impl_type = ast.self_ty.as_ref().clone();
    let new = get_new(&mut ast.items).expect(
        "When using #[component] macro on the impl block it's expected to contain a new() \
         function. Otherwise use #[derive(Builder)] on the struct.",
    );

    let args: Vec<_> = new
        .sig
        .inputs
        .iter_mut()
        .map(|arg| match arg {
            syn::FnArg::Typed(targ) => targ,
            _ => panic!("Unexpected argument in new() function"),
        })
        .map(|arg| {
            (
                match arg.pat.as_ref() {
                    syn::Pat::Ident(ident) => ident.ident.clone(),
                    _ => panic!("Unexpected format of arguments in new() function"),
                },
                arg.ty.as_ref().clone(),
                extract_attr_explicit(&mut arg.attrs),
            )
        })
        .collect();

    let scope_type =
        get_scope(&ast.attrs).unwrap_or_else(|| syn::parse_str("::dill::Transient").unwrap());

    let interfaces = get_interfaces(&ast.attrs);
    let meta = get_meta(&ast.attrs);

    let mut stream: TokenStream = quote! { #ast }.into();
    let builder: TokenStream = implement_builder(
        &params.vis,
        &impl_type,
        &impl_generics,
        scope_type,
        interfaces,
        meta,
        args,
        None,
    );

    stream.extend(builder);
    stream
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

fn implement_new(
    impl_type: &syn::Type,
    impl_generics: &syn::Generics,
    args: &[(syn::Ident, syn::Type, bool)],
) -> TokenStream {
    // Note: `new()` only carries the bounds that user declared on the struct, so
    // it's usable even when the type is not injectable
    let (impl_g, _, where_clause) = impl_generics.split_for_impl();

    let mut arg_decl = Vec::new();
    let mut field_init = Vec::new();

    for (name, ty, is_explicit) in args {
        if !is_explicit && types::is_phantom_data(ty) {
            field_init.push(quote! { #name: ::std::marker::PhantomData });
        } else {
            arg_decl.push(quote! { #name: #ty });
            field_init.push(quote! { #name });
        }
    }

    quote! {
        impl #impl_g #impl_type #where_clause {
            #[allow(clippy::too_many_arguments)]
            pub fn new(
                #(#arg_decl),*
            ) -> Self {
                Self {
                    #(#field_init),*
                }
            }
        }
    }
    .into()
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[allow(clippy::too_many_arguments)]
fn implement_builder(
    impl_vis: &syn::Visibility,
    impl_type: &syn::Type,
    impl_generics: &syn::Generics,
    scope_type: syn::Path,
    interfaces: Vec<syn::Type>,
    meta: Vec<syn::ExprStruct>,
    args: Vec<(syn::Ident, syn::Type, bool)>,
    // When specified the instance will be constructed via struct literal using
    // this path, otherwise via `Impl::new()`
    impl_ctor_path: Option<proc_macro2::TokenStream>,
) -> TokenStream {
    let builder_name = match get_builder_name(impl_type) {
        Ok(name) => name,
        Err(err) => return err.to_compile_error().into(),
    };

    // Builder struct carries the same generic params and bounds as the component
    let (struct_generics, ty_generics, struct_where) = impl_generics.split_for_impl();
    let builder_type = quote! { #builder_name #ty_generics };

    // All builder-related impls additionally carry the bounds that generated code
    // requires (e.g. `T: Clone` for by-value injection, `Impl: Iface` for
    // interface bindings), so users don't have to repeat them on the struct
    let impl_generics_ext = with_predicates(
        impl_generics,
        implied_predicates(impl_type, impl_generics, &interfaces, &args),
    );
    let (impl_g, _, impl_where) = impl_generics_ext.split_for_impl();

    // Unused type params are not allowed, so we add a phantom field to the builder.
    // Using `fn() -> *const T` keeps the builder `Send + Sync` regardless of `T`.
    let type_params: Vec<_> = impl_generics.type_params().map(|tp| &tp.ident).collect();
    let (phantom_field, phantom_field_ctor) = if type_params.is_empty() {
        (
            proc_macro2::TokenStream::new(),
            proc_macro2::TokenStream::new(),
        )
    } else {
        (
            quote! { dill_builder_phantom: ::std::marker::PhantomData<fn() -> (#(*const #type_params,)*)>, },
            quote! { dill_builder_phantom: ::std::marker::PhantomData, },
        )
    };

    let arg_name: Vec<_> = args.iter().map(|(name, _, _)| name).collect();

    let meta_provide: Vec<_> = meta
        .iter()
        .enumerate()
        .map(|(i, e)| implement_meta_provide(i, e))
        .collect();
    let meta_vars: Vec<_> = meta
        .iter()
        .enumerate()
        .map(|(i, e)| implement_meta_var(i, e))
        .collect();

    let mut arg_override_fn_field = Vec::new();
    let mut arg_override_fn_field_ctor = Vec::new();
    let mut arg_override_setters = Vec::new();
    let mut arg_prepare_dependency = Vec::new();
    let mut arg_provide_dependency = Vec::new();
    let mut arg_dependency_info = Vec::new();

    for (name, typ, is_explicit) in &args {
        let (
            override_fn_field,
            override_fn_field_ctor,
            override_setters,
            prepare_dependency,
            provide_dependency,
            dependency_info,
        ) = implement_arg(name, typ, &builder_type, &scope_type, *is_explicit);

        arg_override_fn_field.push(override_fn_field);
        arg_override_fn_field_ctor.push(override_fn_field_ctor);
        arg_override_setters.push(override_setters);
        arg_prepare_dependency.push(prepare_dependency);
        arg_provide_dependency.push(provide_dependency);
        arg_dependency_info.push(dependency_info);
    }

    arg_override_fn_field.retain(|t| !t.is_empty());
    arg_override_fn_field_ctor.retain(|t| !t.is_empty());
    arg_override_setters.retain(|t| !t.is_empty());
    arg_prepare_dependency.retain(|t| !t.is_empty());
    arg_provide_dependency.retain(|t| !t.is_empty());
    arg_dependency_info.retain(|t| !t.is_empty());

    let explicit_arg_decl: Vec<_> = args
        .iter()
        .filter(|(_, _, is_explicit)| *is_explicit)
        .map(|(ident, ty, _)| quote! { #ident: #ty })
        .collect();
    let explicit_arg_provide: Vec<_> = args
        .iter()
        .filter(|(_, _, is_explicit)| *is_explicit)
        .map(|(ident, _, _)| quote! { #ident })
        .collect();

    let ctor = if let Some(impl_ctor_path) = impl_ctor_path {
        // Use field init shorthand where possible to avoid tripping
        // `clippy::redundant_field_names` on user spans
        let field_init = arg_name
            .iter()
            .zip(&arg_provide_dependency)
            .map(|(name, provide)| {
                if provide.to_string() == name.to_string() {
                    quote! { #name }
                } else {
                    quote! { #name: #provide }
                }
            });
        quote! {
            #impl_ctor_path {
                #( #field_init, )*
            }
        }
    } else {
        quote! {
            <#impl_type>::new(#( #arg_provide_dependency, )*)
        }
    };

    let component_or_explicit_factory = if explicit_arg_decl.is_empty() {
        quote! {
            impl #impl_g ::dill::Component for #impl_type #impl_where {
                type Impl = #impl_type;
                type Builder = #builder_type;

                fn builder() -> Self::Builder {
                    <#builder_type>::new()
                }
            }
        }
    } else {
        quote! {
            impl #impl_g #impl_type #impl_where {
                #[allow(clippy::too_many_arguments)]
                pub fn builder(
                    #(#explicit_arg_decl),*
                ) -> #builder_type {
                    <#builder_type>::new(
                        #(#explicit_arg_provide),*
                    )
                }
            }
        }
    };

    let cast_to_impls: Vec<_> = interfaces
        .iter()
        .map(|iface| {
            // Only require bounds needed for the coercion so that `CastTo` remains usable
            // with manual `bind()` even if the type can't be built by the macro builder
            let generics = with_predicates(
                impl_generics,
                implied_interface_predicates(impl_type, impl_generics, iface),
            );
            let (impl_g, _, impl_where) = generics.split_for_impl();
            quote! {
                impl #impl_g ::dill::CastTo<#iface> for #impl_type #impl_where {
                    fn cast(self: ::std::sync::Arc<Self>) -> ::std::sync::Arc<#iface> {
                        self
                    }
                }
            }
        })
        .collect();

    let builder = quote! {
        #impl_vis struct #builder_name #struct_generics #struct_where {
            dill_builder_scope: #scope_type,
            #phantom_field
            #(#arg_override_fn_field),*
        }

        impl #impl_g #builder_type #impl_where {
            #( #meta_vars )*

            pub fn new(
                #(#explicit_arg_decl),*
            ) -> Self {
                Self {
                    dill_builder_scope: #scope_type::new(),
                    #phantom_field_ctor
                    #(#arg_override_fn_field_ctor),*
                }
            }

            #( #arg_override_setters )*

            fn build(&self, cat: &::dill::Catalog, ctx: &::dill::InjectionContext) -> Result<#impl_type, ::dill::InjectionError> {
                let ctx_build = ctx.push_build(self);
                let ctx = &ctx_build;

                use ::dill::DependencySpec;
                #( #arg_prepare_dependency )*
                Ok(#ctor)
            }
        }

        impl #impl_g ::dill::Builder for #builder_type #impl_where {
            fn instance_type(&self) -> ::dill::TypeInfo {
                ::dill::TypeInfo::of::<#impl_type>()
            }

            fn scope_type(&self) -> ::dill::TypeInfo {
                ::dill::TypeInfo::of::<#scope_type>()
            }

            fn interfaces(&self, clb: &mut dyn FnMut(&::dill::TypeInfo) -> bool) {
                #(
                    if !clb(&::dill::TypeInfo::of::<#interfaces>()) { return }
                )*
            }

            fn dependencies(&self, clb: &mut dyn FnMut(&::dill::DependencyInfo) -> bool) {
                #(
                    if !clb(& #arg_dependency_info) { return }
                )*
            }

            fn metadata<'a>(&'a self, clb: & mut dyn FnMut(&'a dyn std::any::Any) -> bool) {
                #( #meta_provide )*
            }

            fn get_any(&self, cat: &::dill::Catalog, ctx: &::dill::InjectionContext) -> Result<::std::sync::Arc<dyn ::std::any::Any + Send + Sync>, ::dill::InjectionError> {
                Ok(::dill::TypedBuilder::get_with_context(self, cat, ctx)?)
            }
        }

        impl #impl_g ::dill::TypedBuilder<#impl_type> for #builder_type #impl_where {
            fn get_with_context(&self, cat: &::dill::Catalog, ctx: &::dill::InjectionContext) -> Result<std::sync::Arc<#impl_type>, ::dill::InjectionError> {
                use ::dill::Scope;

                let inst = self.dill_builder_scope.get_or_create(cat, || {
                    let inst = self.build(cat, ctx)?;
                    Ok(::std::sync::Arc::new(inst))
                })?;

                Ok(inst.downcast().unwrap())
            }

            fn bind_interfaces(&self, cat: &mut ::dill::CatalogBuilder) {
                #(
                    cat.bind::<#interfaces, #impl_type>();
                )*
            }
        }

        #( #cast_to_impls )*

        #(
            // Allows casting TypedBuilder<T> into TypedBuilder<dyn I> for all declared interfaces
            impl #impl_g ::dill::TypedBuilderCast<#interfaces> for #builder_type #impl_where {
                fn cast(self) -> impl ::dill::TypedBuilder<#interfaces> {
                    ::dill::TypedBuilderCasted::<Self, #impl_type, #interfaces>::new(self)
                }
            }
        )*
    };

    quote! {
        #component_or_explicit_factory

        #builder
    }
    .into()
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

fn implement_arg(
    name: &syn::Ident,
    typ: &syn::Type,
    builder: &proc_macro2::TokenStream,
    scope_type: &syn::Path,
    is_explicit: bool,
) -> (
    proc_macro2::TokenStream, // override_fn_field
    proc_macro2::TokenStream, // override_fn_field_ctor
    proc_macro2::TokenStream, // override_setters
    proc_macro2::TokenStream, // prepare_dependency
    proc_macro2::TokenStream, // provide_dependency
    proc_macro2::TokenStream, // dependency_info
) {
    let override_fn_name = format_ident!("arg_{}_fn", name);

    let injection_type = if is_explicit {
        InjectionType::Value { typ: typ.clone() }
    } else {
        types::deduce_injection_type(typ)
    };

    // Not a dependency - simply provide the marker value to the constructor
    if let InjectionType::PhantomData = injection_type {
        return (
            proc_macro2::TokenStream::new(),
            proc_macro2::TokenStream::new(),
            proc_macro2::TokenStream::new(),
            proc_macro2::TokenStream::new(),
            quote! { ::std::marker::PhantomData },
            proc_macro2::TokenStream::new(),
        );
    }

    // Used to declare the field that stores the override factory function or
    // an explicit argument
    let override_fn_field = if is_explicit {
        quote! { #name: #typ }
    } else {
        match &injection_type {
            InjectionType::Reference { .. }
            | InjectionType::Catalog
            | InjectionType::CatalogRef
            | InjectionType::CatalogWeakRef => proc_macro2::TokenStream::new(),
            _ => quote! {
                #override_fn_name: Option<Box<dyn Fn(&::dill::Catalog) -> Result<#typ, ::dill::InjectionError> + Send + Sync>>
            },
        }
    };

    // Used initialize the field that stores the override factory function or
    // an explicit argument
    let override_fn_field_ctor = if is_explicit {
        quote! { #name }
    } else {
        match &injection_type {
            InjectionType::Reference { .. }
            | InjectionType::Catalog
            | InjectionType::CatalogRef
            | InjectionType::CatalogWeakRef => proc_macro2::TokenStream::new(),
            _ => quote! { #override_fn_name: None },
        }
    };

    // Used to create with_* and with_*_fn setters for dependency overrides
    let override_setters = if is_explicit {
        proc_macro2::TokenStream::new()
    } else {
        match &injection_type {
            InjectionType::Reference { .. }
            | InjectionType::Catalog
            | InjectionType::CatalogRef
            | InjectionType::CatalogWeakRef => proc_macro2::TokenStream::new(),
            _ => {
                let setter_val_name = format_ident!("with_{}", name);
                let setter_fn_name = format_ident!("with_{}_fn", name);
                quote! {
                    pub fn #setter_val_name(mut self, val: #typ) -> #builder {
                        self.#override_fn_name = Some(Box::new(move |_| Ok(val.clone())));
                        self
                    }

                    pub fn #setter_fn_name(
                        mut self,
                        fun: impl Fn(&::dill::Catalog) -> Result<#typ, ::dill::InjectionError> + 'static + Send + Sync
                    ) -> #builder {
                        self.#override_fn_name = Some(Box::new(fun));
                        self
                    }
                }
            }
        }
    };

    // Used in TBuilder::build() to extract the dependency from the catalog
    let prepare_dependency = if is_explicit {
        proc_macro2::TokenStream::new()
    } else {
        let do_get_dependency = get_do_get_dependency(&injection_type, scope_type);
        match &injection_type {
            InjectionType::Reference { .. }
            | InjectionType::Catalog
            | InjectionType::CatalogRef
            | InjectionType::CatalogWeakRef => {
                quote! { let #name = #do_get_dependency; }
            }
            _ => quote! {
                let #name = match &self.#override_fn_name {
                    Some(fun) => fun(cat)?,
                    _ => #do_get_dependency,
                };
            },
        }
    };

    // Called to provide dependency value to T's constructor
    let provide_dependency = if is_explicit {
        quote! { self.#name.clone() }
    } else {
        match &injection_type {
            InjectionType::Reference { .. } => {
                quote! { #name.as_ref() }
            }
            _ => quote! { #name },
        }
    };

    // Called to provide dependency info metadata
    let dependency_info = if is_explicit {
        proc_macro2::TokenStream::new()
    } else {
        let info = get_do_get_dependency_info(&injection_type);
        match &injection_type {
            InjectionType::Reference { .. }
            | InjectionType::Catalog
            | InjectionType::CatalogRef
            | InjectionType::CatalogWeakRef => info,
            _ => quote! { #info.bound(self.#override_fn_name.is_some()) },
        }
    };

    (
        override_fn_field,
        override_fn_field_ctor,
        override_setters,
        prepare_dependency,
        provide_dependency,
        dependency_info,
    )
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

fn get_do_get_dependency(
    injection_type: &InjectionType,
    scope_type: &syn::Path,
) -> proc_macro2::TokenStream {
    match injection_type {
        InjectionType::Catalog => {
            assert!(
                scope_type.segments.last().unwrap().ident == "Transient",
                "`Catalog` can only be injected by value into components in a `Transient` scope \
                 as they guarantee a short lifetime. Injecting catalog into other scopes may \
                 result in cyclic references and resource leaks."
            );
            quote! { cat.clone() }
        }
        InjectionType::CatalogRef => quote! { cat },
        InjectionType::CatalogWeakRef => quote! { cat.weak_ref() },
        InjectionType::Arc { inner } | InjectionType::Reference { inner } => {
            quote! { cat.get_with_context::<::dill::OneOf::<#inner>>(ctx)? }
        }
        InjectionType::Option { element } => match element.as_ref() {
            InjectionType::Arc { inner } => {
                quote! { cat.get_with_context::<::dill::Maybe::<::dill::OneOf::<#inner>>>(ctx)? }
            }
            InjectionType::Value { typ } => {
                quote! { cat.get_with_context::<::dill::Maybe::<::dill::OneOf::<#typ>>>(ctx)?.map(|v| v.as_ref().clone()) }
            }
            _ => {
                unimplemented!("Currently only Option<Arc<Iface>> and Option<Value> are supported")
            }
        },
        InjectionType::Lazy { element } => match element.as_ref() {
            InjectionType::Arc { inner } => {
                quote! { cat.get_with_context::<::dill::specs::Lazy::<::dill::OneOf::<#inner>>>(ctx)? }
            }
            _ => unimplemented!("Currently only Lazy<Arc<Iface>> is supported"),
        },
        InjectionType::Vec { item } => match item.as_ref() {
            InjectionType::Arc { inner } => {
                quote! { cat.get_with_context::<::dill::AllOf::<#inner>>(ctx)? }
            }
            _ => unimplemented!("Currently only Vec<Arc<Iface>> is supported"),
        },
        InjectionType::Value { typ } => {
            quote! { cat.get_with_context::<::dill::OneOf::<#typ>>(ctx).map(|v| v.as_ref().clone())? }
        }
        InjectionType::PhantomData => quote! { ::std::marker::PhantomData },
    }
}

fn get_do_get_dependency_info(injection_type: &InjectionType) -> proc_macro2::TokenStream {
    match injection_type {
        InjectionType::Catalog | InjectionType::CatalogRef => {
            quote! { ::dill::DependencyInfo::of::<::dill::Catalog, ::dill::specs::OneOf::<::dill::Catalog>>() }
        }
        InjectionType::CatalogWeakRef => {
            quote! { ::dill::DependencyInfo::of::<::dill::CatalogWeakRef, ::dill::specs::OneOf::<::dill::CatalogWeakRef>>() }
        }
        InjectionType::Arc { inner } | InjectionType::Reference { inner } => quote! {
            ::dill::DependencyInfo::of::<#inner, ::dill::specs::OneOf::<#inner>>()
        },
        InjectionType::Option { element } => match element.as_ref() {
            InjectionType::Arc { inner } => {
                quote! {
                    ::dill::DependencyInfo::of::<#inner, ::dill::specs::Maybe::<::dill::OneOf::<#inner>>>()
                }
            }
            InjectionType::Value { typ } => {
                quote! {
                    ::dill::DependencyInfo::of::<#typ, ::dill::specs::Maybe::<::dill::OneOf::<#typ>>>()
                }
            }
            _ => {
                unimplemented!("Currently only Option<Arc<Iface>> and Option<Value> are supported")
            }
        },
        InjectionType::Lazy { element } => match element.as_ref() {
            InjectionType::Arc { inner } => {
                quote! {
                    ::dill::DependencyInfo::of::<#inner, ::dill::specs::Lazy::<::dill::OneOf::<#inner>>>()
                }
            }
            _ => unimplemented!("Currently only Lazy<Arc<Iface>> is supported"),
        },
        InjectionType::Vec { item } => match item.as_ref() {
            InjectionType::Arc { inner } => quote! {
                ::dill::DependencyInfo::of::<#inner, ::dill::specs::AllOf::<#inner>>()
            },
            _ => unimplemented!("Currently only Vec<Arc<Iface>> is supported"),
        },
        InjectionType::Value { typ } => {
            quote! {
                ::dill::DependencyInfo::of::<#typ, ::dill::specs::OneOf::<#typ>>()
            }
        }
        InjectionType::PhantomData => {
            unreachable!("PhantomData is not a dependency")
        }
    }
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////
// Generics
////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

fn check_generics(generics: &syn::Generics) -> syn::Result<()> {
    for param in &generics.params {
        if let syn::GenericParam::Lifetime(lt) = param {
            return Err(syn::Error::new_spanned(
                lt,
                "#[component] does not support lifetime parameters as components must be 'static",
            ));
        }
    }
    Ok(())
}

/// Derives the builder name from the last segment of the type path, e.g.
/// `Foo<T>` -> `FooBuilder`
fn get_builder_name(impl_type: &syn::Type) -> syn::Result<syn::Ident> {
    if let syn::Type::Path(type_path) = impl_type
        && type_path.qself.is_none()
        && let Some(segment) = type_path.path.segments.last()
    {
        return Ok(format_ident!("{}Builder", segment.ident));
    }
    Err(syn::Error::new_spanned(
        impl_type,
        "#[component] can only be used on named types",
    ))
}

fn with_predicates(
    generics: &syn::Generics,
    predicates: Vec<syn::WherePredicate>,
) -> syn::Generics {
    let mut generics = generics.clone();
    if !predicates.is_empty() {
        generics.make_where_clause().predicates.extend(predicates);
    }
    generics
}

/// Bounds that all generic components need: instances are identified by
/// [`std::any::TypeId`] and thus must be `'static`
fn implied_base_predicates(generics: &syn::Generics) -> Vec<syn::WherePredicate> {
    generics
        .type_params()
        .map(|tp| {
            let ident = &tp.ident;
            syn::parse_quote! { #ident: 'static }
        })
        .collect()
}

/// Bounds required to coerce `Arc<Impl>` into `Arc<Iface>`. When `Iface` is
/// a trait object we require `Impl` to implement all of its traits.
fn implied_interface_predicates(
    impl_type: &syn::Type,
    generics: &syn::Generics,
    iface: &syn::Type,
) -> Vec<syn::WherePredicate> {
    // Non-generic types don't need any extra bounds
    if generics.params.is_empty() {
        return Vec::new();
    }

    let mut predicates = implied_base_predicates(generics);
    predicates.push(syn::parse_quote! { #iface: 'static });

    let mut iface = iface;
    loop {
        match iface {
            syn::Type::Paren(t) => iface = &t.elem,
            syn::Type::Group(t) => iface = &t.elem,
            _ => break,
        }
    }

    if let syn::Type::TraitObject(obj) = iface {
        for bound in &obj.bounds {
            match bound {
                syn::TypeParamBound::Trait(tb) => {
                    predicates.push(syn::parse_quote! { #impl_type: #tb });
                }
                syn::TypeParamBound::Lifetime(lt) => {
                    predicates.push(syn::parse_quote! { #impl_type: #lt });
                }
                _ => {}
            }
        }
    }

    predicates
}

/// Bounds that the generated builder code requires from a generic component
fn implied_predicates(
    impl_type: &syn::Type,
    generics: &syn::Generics,
    interfaces: &[syn::Type],
    args: &[(syn::Ident, syn::Type, bool)],
) -> Vec<syn::WherePredicate> {
    // Non-generic types don't need any extra bounds
    if generics.params.is_empty() {
        return Vec::new();
    }

    let mut predicates = implied_base_predicates(generics);
    predicates.push(syn::parse_quote! { #impl_type: Send + Sync + 'static });

    for (_, typ, is_explicit) in args {
        let injection_type = if *is_explicit {
            InjectionType::Value { typ: typ.clone() }
        } else {
            types::deduce_injection_type(typ)
        };
        predicates.extend(implied_injection_predicates(&injection_type));
    }

    for iface in interfaces {
        predicates.extend(implied_interface_predicates(impl_type, generics, iface));
    }

    predicates
}

fn implied_injection_predicates(injection_type: &InjectionType) -> Vec<syn::WherePredicate> {
    match injection_type {
        InjectionType::Catalog
        | InjectionType::CatalogRef
        | InjectionType::CatalogWeakRef
        | InjectionType::PhantomData => Vec::new(),
        InjectionType::Arc { inner } | InjectionType::Reference { inner } => {
            vec![syn::parse_quote! { #inner: Send + Sync + 'static }]
        }
        InjectionType::Value { typ } => {
            vec![syn::parse_quote! { #typ: Clone + Send + Sync + 'static }]
        }
        InjectionType::Option { element }
        | InjectionType::Vec { item: element }
        | InjectionType::Lazy { element } => implied_injection_predicates(element),
    }
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

fn implement_meta_var(index: usize, expr: &syn::ExprStruct) -> proc_macro2::TokenStream {
    let ident = format_ident!("_meta_{index}");
    let typ = &expr.path;
    quote! {
        const #ident: #typ = #expr;
    }
}

fn implement_meta_provide(index: usize, _expr: &syn::ExprStruct) -> proc_macro2::TokenStream {
    let ident = format_ident!("_meta_{index}");
    quote! {
        if !clb(&Self::#ident) { return }
    }
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

/// Searches for `#[scope(X)]` attribute and returns `X`
fn get_scope(attrs: &Vec<syn::Attribute>) -> Option<syn::Path> {
    let mut scope = None;

    for attr in attrs {
        if is_dill_attr(attr, "scope") {
            attr.parse_nested_meta(|meta| {
                scope = Some(meta.path);
                Ok(())
            })
            .expect("Could not parse scope");
        }
    }

    scope
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

/// Searches for all `#[interface(X)]` attributes and returns all types
fn get_interfaces(attrs: &Vec<syn::Attribute>) -> Vec<syn::Type> {
    let mut interfaces = Vec::new();

    for attr in attrs {
        if is_dill_attr(attr, "interface") {
            let iface = attr.parse_args().unwrap();
            interfaces.push(iface);
        }
    }

    interfaces
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

/// Searches for all `#[meta(X)]` attributes and returns all expressions
fn get_meta(attrs: &Vec<syn::Attribute>) -> Vec<syn::ExprStruct> {
    let mut meta = Vec::new();

    for attr in attrs {
        if is_dill_attr(attr, "meta") {
            let expr = attr.parse_args().unwrap();
            meta.push(expr);
        }
    }

    meta
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

fn is_dill_attr<I: ?Sized>(attr: &syn::Attribute, ident: &I) -> bool
where
    syn::Ident: PartialEq<I>,
{
    if attr.path().is_ident(ident) {
        true
    } else {
        attr.path().segments.len() == 2
            && &attr.path().segments[0].ident == "dill"
            && attr.path().segments[1].ident == *ident
    }
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

/// Searches `impl` block for `new()` method
fn get_new(impl_items: &mut [syn::ImplItem]) -> Option<&mut syn::ImplItemFn> {
    impl_items
        .iter_mut()
        .filter_map(|i| match i {
            syn::ImplItem::Fn(m) => Some(m),
            _ => None,
        })
        .find(|m| m.sig.ident == "new")
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

fn extract_attr_explicit(attrs: &mut Vec<syn::Attribute>) -> bool {
    let mut present = false;
    attrs.retain_mut(|attr| {
        if is_attr_explicit(attr) {
            present = true;
            false
        } else {
            true
        }
    });
    present
}

fn is_attr_explicit(attr: &syn::Attribute) -> bool {
    if !is_dill_attr(attr, "component") {
        return false;
    }
    let syn::Meta::List(meta) = &attr.meta else {
        return false;
    };
    meta.tokens.to_string().contains("explicit")
}
