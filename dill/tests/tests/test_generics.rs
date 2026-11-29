use std::fmt::Display;
use std::marker::PhantomData;
use std::sync::Arc;

use dill::*;

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////
// Generic components
////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[test]
fn test_generic_type_from_struct() {
    trait A: Send + Sync {
        fn test(&self) -> String;
    }

    // Note: no bounds on `T` - they are implied by `#[interface]` and the
    // by-value injection of `t`
    #[component]
    #[interface(dyn A)]
    struct AImpl<T> {
        t: T,
    }

    impl<T> A for AImpl<T>
    where
        T: Display + Send + Sync,
    {
        fn test(&self) -> String {
            format!("aimpl::{}", self.t)
        }
    }

    #[derive(Clone)]
    struct B(String);

    impl Display for B {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "{}", self.0)
        }
    }

    let cat = CatalogBuilder::new()
        .add::<AImpl<B>>()
        .add_value(B("foo".to_owned()))
        .build();

    let inst = cat.get::<OneOf<dyn A>>().unwrap();
    assert_eq!(inst.test(), "aimpl::foo");

    let inst = cat.get_one::<AImpl<B>>().unwrap();
    assert_eq!(inst.test(), "aimpl::foo");

    // Generated `new()` is generic too
    let inst = AImpl::new(B("bar".to_owned()));
    assert_eq!(inst.test(), "aimpl::bar");
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[test]
fn test_generic_type_from_impl() {
    trait A: Send + Sync {
        fn test(&self) -> String;
    }

    struct AImpl<T> {
        b: String,
        _p: PhantomData<T>,
    }

    #[component]
    #[interface(dyn A)]
    impl<T> AImpl<T> {
        pub fn new(bee: &B) -> Self {
            Self {
                b: bee.0.clone(),
                _p: PhantomData,
            }
        }
    }

    impl<T: Send + Sync> A for AImpl<T> {
        fn test(&self) -> String {
            format!("aimpl::{}::{}", self.b, std::any::type_name::<T>())
        }
    }

    struct B(String);

    let cat = CatalogBuilder::new()
        .add::<AImpl<u8>>()
        .add::<AImpl<u16>>()
        .add_value(B("foo".to_owned()))
        .build();

    assert_eq!(cat.get_one::<AImpl<u8>>().unwrap().test(), "aimpl::foo::u8");
    assert_eq!(
        cat.get_one::<AImpl<u16>>().unwrap().test(),
        "aimpl::foo::u16"
    );

    // Different instantiations are different components
    let mut all: Vec<_> = cat
        .get::<AllOf<dyn A>>()
        .unwrap()
        .iter()
        .map(|a| a.test())
        .collect();
    all.sort();
    assert_eq!(all, ["aimpl::foo::u16", "aimpl::foo::u8"]);
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[test]
fn test_generic_type_with_bounds_and_where_clause() {
    trait Named {
        fn name() -> &'static str;
    }

    #[derive(Clone)]
    struct X;
    impl Named for X {
        fn name() -> &'static str {
            "x"
        }
    }

    #[component]
    struct AImpl<T: Named, U>
    where
        U: Display,
    {
        t: T,
        u: U,
    }

    impl<T: Named, U: Display> AImpl<T, U> {
        fn test(&self) -> String {
            let _ = &self.t;
            format!("{}::{}", T::name(), self.u)
        }
    }

    let cat = CatalogBuilder::new()
        .add::<AImpl<X, i32>>()
        .add_value(X)
        .add_value(42i32)
        .build();

    assert_eq!(cat.get_one::<AImpl<X, i32>>().unwrap().test(), "x::42");
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[test]
fn test_generic_type_phantom_data_in_struct() {
    #[component]
    struct Tagged<T> {
        name: String,
        _p: PhantomData<T>,
    }

    impl<T> Tagged<T> {
        fn test(&self) -> String {
            format!("{}::{}", self.name, std::any::type_name::<T>())
        }
    }

    // `PhantomData` is not part of the generated `new()`
    let t = Tagged::<u8>::new("foo".to_owned());
    assert_eq!(t.test(), "foo::u8");

    // ...and not a dependency
    let b = Tagged::<u8>::builder();
    assert_eq!(b.dependencies_get_all().len(), 1);

    let cat = CatalogBuilder::new()
        .add::<Tagged<u8>>()
        .add_value("bar".to_owned())
        .build();

    assert_eq!(cat.get_one::<Tagged<u8>>().unwrap().test(), "bar::u8");
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[test]
fn test_generic_type_over_interface() {
    trait B: Send + Sync {
        fn test(&self) -> String;
    }

    #[component]
    #[interface(dyn B)]
    struct BImpl;
    impl B for BImpl {
        fn test(&self) -> String {
            "bimpl".to_owned()
        }
    }

    // Unsized type parameters can be used to inject trait objects
    #[component]
    struct AImpl<I: ?Sized> {
        b: Arc<I>,
        bs: Vec<Arc<I>>,
        maybe_b: Option<Arc<I>>,
        lazy_b: Lazy<Arc<I>>,
    }

    let cat = CatalogBuilder::new()
        .add::<AImpl<dyn B>>()
        .add::<BImpl>()
        .build();

    let a = cat.get_one::<AImpl<dyn B>>().unwrap();
    assert_eq!(a.b.test(), "bimpl");
    assert_eq!(a.bs.len(), 1);
    assert_eq!(a.maybe_b.as_ref().unwrap().test(), "bimpl");
    assert_eq!(a.lazy_b.get().unwrap().test(), "bimpl");
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[test]
fn test_generic_type_explicit_args() {
    trait A: Send + Sync {
        fn test(&self) -> String;
    }

    #[component]
    #[interface(dyn A)]
    struct AImpl<T> {
        prefix: String,
        #[component(explicit)]
        value: T,
    }

    impl<T: Display + Send + Sync> A for AImpl<T> {
        fn test(&self) -> String {
            format!("{}::{}", self.prefix, self.value)
        }
    }

    let cat = CatalogBuilder::new()
        .add_builder(AImpl::<i32>::builder(42))
        .add_value("foo".to_owned())
        .build();

    assert_eq!(cat.get_one::<dyn A>().unwrap().test(), "foo::42");
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[test]
fn test_generic_type_builder_overrides() {
    #[component]
    struct AImpl<T> {
        value: T,
    }

    let cat = CatalogBuilder::new()
        .add_builder(AImpl::<i32>::builder().with_value(42))
        .build();

    assert_eq!(cat.get_one::<AImpl<i32>>().unwrap().value, 42);
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[test]
fn test_generic_type_const_params() {
    #[component]
    struct Buf<const N: usize> {
        data: [u8; N],
    }

    let cat = CatalogBuilder::new()
        .add::<Buf<4>>()
        .add_value([1u8, 2, 3, 4])
        .build();

    assert_eq!(cat.get_one::<Buf<4>>().unwrap().data, [1, 2, 3, 4]);
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[test]
fn test_generic_type_scopes_are_per_instantiation() {
    #[component]
    #[scope(Singleton)]
    struct AImpl<T> {
        _p: PhantomData<T>,
    }

    let cat = CatalogBuilder::new()
        .add::<AImpl<u8>>()
        .add::<AImpl<u16>>()
        .build();

    let a1 = cat.get_one::<AImpl<u8>>().unwrap();
    let a2 = cat.get_one::<AImpl<u8>>().unwrap();
    assert!(Arc::ptr_eq(&a1, &a2));

    let b = cat.get_one::<AImpl<u16>>().unwrap();
    assert_ne!(Arc::as_ptr(&a1).cast::<()>(), Arc::as_ptr(&b).cast::<()>());
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[test]
fn test_generic_type_builder_cast() {
    trait A: Send + Sync {
        fn test(&self) -> String;
    }

    #[component]
    #[interface(dyn A)]
    struct AImpl<T> {
        _p: PhantomData<T>,
    }

    impl<T: Send + Sync> A for AImpl<T> {
        fn test(&self) -> String {
            std::any::type_name::<T>().to_owned()
        }
    }

    let builder: Box<dyn TypedBuilder<dyn A>> = Box::new(AImpl::<u8>::builder().cast());
    assert_eq!(builder.instance_type(), TypeInfo::of::<AImpl<u8>>(),);

    let cat = CatalogBuilder::new().build();
    assert_eq!(builder.get(&cat).unwrap().test(), "u8");
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[test]
fn test_generic_type_metadata() {
    #[derive(Debug, PartialEq, Eq)]
    struct Desc {
        name: &'static str,
    }

    #[component]
    #[meta(Desc { name: "foo" })]
    struct AImpl<T> {
        _p: PhantomData<T>,
    }

    let cat = CatalogBuilder::new().add::<AImpl<u8>>().build();
    let b = cat.builders().next().unwrap();
    assert_eq!(b.metadata_get_first::<Desc>(), Some(&Desc { name: "foo" }));
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////
// Generic interfaces
////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

trait Repo<T>: Send + Sync {
    fn get(&self) -> T;
}

#[test]
fn test_generic_interface_concrete() {
    #[component]
    #[interface(dyn Repo<String>)]
    struct StrRepo;
    impl Repo<String> for StrRepo {
        fn get(&self) -> String {
            "foo".to_owned()
        }
    }

    #[component]
    #[interface(dyn Repo<i32>)]
    struct IntRepo;
    impl Repo<i32> for IntRepo {
        fn get(&self) -> i32 {
            42
        }
    }

    #[component]
    struct Service {
        strs: Arc<dyn Repo<String>>,
        ints: Arc<dyn Repo<i32>>,
    }

    let cat = CatalogBuilder::new()
        .add::<StrRepo>()
        .add::<IntRepo>()
        .add::<Service>()
        .build();

    let svc = cat.get_one::<Service>().unwrap();
    assert_eq!(svc.strs.get(), "foo");
    assert_eq!(svc.ints.get(), 42);
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[test]
fn test_generic_interface_generic_impl() {
    // A single generic implementation bound to a generic interface
    #[component]
    #[interface(dyn Repo<T>)]
    struct InMemRepo<T> {
        value: T,
    }

    impl<T: Clone + Send + Sync> Repo<T> for InMemRepo<T> {
        fn get(&self) -> T {
            self.value.clone()
        }
    }

    let cat = CatalogBuilder::new()
        .add::<InMemRepo<String>>()
        .add::<InMemRepo<i32>>()
        .add_value("foo".to_owned())
        .add_value(42i32)
        .build();

    assert_eq!(cat.get_one::<dyn Repo<String>>().unwrap().get(), "foo");
    assert_eq!(cat.get_one::<dyn Repo<i32>>().unwrap().get(), 42);
    assert!(cat.get_one::<dyn Repo<u8>>().is_err());

    let b = cat.builders_for::<dyn Repo<i32>>().next().unwrap();
    assert_eq!(b.instance_type(), TypeInfo::of::<InMemRepo<i32>>());
    assert_eq!(
        b.interfaces_get_all(),
        vec![TypeInfo::of::<dyn Repo<i32>>()]
    );
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[test]
fn test_generic_interface_associated_type() {
    trait Handler: Send + Sync {
        type Event;
        fn handle(&self, e: Self::Event) -> String;
    }

    #[component]
    #[interface(dyn Handler<Event = E>)]
    struct LogHandler<E> {
        _p: PhantomData<E>,
    }

    impl<E: std::fmt::Debug + Send + Sync> Handler for LogHandler<E> {
        type Event = E;
        fn handle(&self, e: E) -> String {
            format!("{e:?}")
        }
    }

    let cat = CatalogBuilder::new()
        .add::<LogHandler<i32>>()
        .add::<LogHandler<&'static str>>()
        .build();

    let h = cat.get_one::<dyn Handler<Event = i32>>().unwrap();
    assert_eq!(h.handle(42), "42");

    let h = cat.get_one::<dyn Handler<Event = &'static str>>().unwrap();
    assert_eq!(h.handle("foo"), "\"foo\"");
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

#[test]
fn test_generic_validation() {
    #[component]
    struct AImpl<T> {
        #[expect(dead_code)]
        value: T,
    }

    let mut b = CatalogBuilder::new();
    b.add::<AImpl<String>>();

    let err = b.validate().unwrap_err();
    assert_eq!(err.errors.len(), 1);
    match &err.errors[0] {
        InjectionError::Unregistered(e) => assert_eq!(e.dep_type, TypeInfo::of::<String>()),
        _ => panic!("Unexpected error"),
    }

    b.add_value("foo".to_owned());
    b.validate().unwrap();
}
