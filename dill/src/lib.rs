#![cfg_attr(feature = "nightly", feature(unsize))]

//! Runtime dependency injection.
//!
//! Documentation is under construction!
//!
//! # Examples
//!
//! ## Basic dependency resolution
//!
//! As a user of type `A` we only care about getting an instance to use - the
//! life-cycle of `A` and its dependencies remain hidden from us.
//!
//! ```
//! use dill::*;
//! use std::sync::Arc;
//!
//! #[component]
//! struct A {
//!     b: Arc<B>,  // An instance of `B` will be resolved and injected when requesting `A`
//! }
//!
//! impl A {
//!     fn foo(&self) -> String {
//!         format!("a::{}", self.b.bar())
//!     }
//! }
//!
//! #[component]
//! struct B;
//!
//! impl B {
//!     fn bar(&self) -> String {
//!         "b".to_string()
//!     }
//! }
//!
//! let catalog = Catalog::builder()
//!   .add::<A>()
//!   .add::<B>()
//!   .build();
//!
//! let a = catalog.get_one::<A>().unwrap();
//! assert_eq!(a.foo(), "a::b");
//! ```
//!
//! ## Using trait objects (aka Interfaces)
//!
//! Every type can be associated with multiple traits that it implements using
//! [`CatalogBuilder::bind()`] method, allowing dynamically picking the best
//! implementation to use (e.g. based on config) or even using multiple
//! implementations at once (e.g. plugins).
//!
//! ```
//! use dill::*;
//! use std::sync::Arc;
//!
//! // An interface that has two implementations below
//! trait A: Send + Sync {
//!     fn foo(&self) -> String;
//! }
//!
//! #[component]
//! #[interface(dyn A)]
//! struct AImpl1;
//! impl A for AImpl1 {
//!     fn foo(&self) -> String {
//!         "aimpl1".to_string()
//!     }
//! }
//!
//! #[component]
//! #[interface(dyn A)]
//! struct AImpl2;
//! impl A for AImpl2 {
//!     fn foo(&self) -> String {
//!         "aimpl2".to_string()
//!     }
//! }
//!
//! let catalog = Catalog::builder()
//!   .add::<AImpl1>()
//!   .add::<AImpl2>()
//!   .build();
//!
//! // AllOf<T> is a DependencySpec that returns instances of all types that implement trait T
//! let ays = catalog.get::<AllOf<dyn A>>().unwrap();
//!
//! let mut foos: Vec<_> = ays.iter().map(|a| a.foo()).collect();
//! foos.sort(); // Order is undefined
//!
//! assert_eq!(foos, vec!["aimpl1".to_owned(), "aimpl2".to_owned()]);
//! ```
//!
//! ## Controlling lifetimes with Scopes
//!
//! The life-cycle of a type is no longer controlled by the user of a type.
//! Author of type `A` below can choose whether `A` should be created per call
//! ([`Transient`]) or reused by all clients ([`Singleton`]).
//!
//! ```
//! use dill::*;
//!
//! #[component]
//! #[scope(Singleton)]
//! struct A {
//!     // Needed for compiler not to optimize type out
//!     name: String,
//! }
//!
//! impl A {
//!     fn test(&self) -> String {
//!         format!("a::{}", self.name)
//!     }
//! }
//!
//! let cat = Catalog::builder()
//!     .add::<A>()
//!     .add_value("foo".to_owned())
//!     .build();
//!
//! let inst1 = cat.get::<OneOf<A>>().unwrap();
//! let inst2 = cat.get::<OneOf<A>>().unwrap();
//!
//! // Expecting Singleton scope to return same instance
//! assert_eq!(
//!     inst1.as_ref() as *const A,
//!     inst2.as_ref() as *const A
//! );
//! ```
//!
//! ## Parametrizing builders
//!
//! Builders can be parametrized during the registration process for convenience
//! (e.g. with values read from configuration).
//!
//! ```
//! use dill::*;
//!
//! #[component]
//! #[scope(Singleton)]
//! struct ConnectionPool {
//!     host: String,
//!     port: i32,
//! }
//!
//! impl ConnectionPool {
//!     fn url(&self) -> String {
//!         format!("http://{}:{}", self.host, self.port)
//!     }
//! }
//!
//! let cat = Catalog::builder()
//!     .add_builder(
//!         ConnectionPool::builder()
//!             .with_host("foo".to_owned())
//!             .with_port(8080),
//!     )
//!     .build();
//!
//! let inst = cat.get::<OneOf<ConnectionPool>>().unwrap();
//! assert_eq!(inst.url(), "http://foo:8080");
//! ```
//!
//! ## Generics
//!
//! Components can be generic and can implement generic interfaces. Each
//! instantiation of a generic type is registered as a separate component.
//!
//! Bounds required by the generated builder (e.g. `T: Clone` for by-value
//! injection, or `Impl: Trait` for `#[interface(dyn Trait)]`) are inferred
//! automatically, so you don't need to repeat them on the struct.
//! `PhantomData` fields are not treated as dependencies.
//!
//! ```
//! use dill::*;
//! use std::sync::Arc;
//!
//! trait Repo<T>: Send + Sync {
//!     fn get(&self) -> T;
//! }
//!
//! #[component]
//! #[interface(dyn Repo<T>)]
//! struct InMemRepo<T> {
//!     value: T,
//! }
//!
//! impl<T: Clone + Send + Sync> Repo<T> for InMemRepo<T> {
//!     fn get(&self) -> T {
//!         self.value.clone()
//!     }
//! }
//!
//! #[component]
//! struct Service {
//!     names: Arc<dyn Repo<String>>,
//!     ages: Arc<dyn Repo<u32>>,
//! }
//!
//! let cat = Catalog::builder()
//!     .add::<InMemRepo<String>>()
//!     .add::<InMemRepo<u32>>()
//!     .add::<Service>()
//!     .add_value("foo".to_owned())
//!     .add_value(42u32)
//!     .build();
//!
//! let svc = cat.get_one::<Service>().unwrap();
//! assert_eq!(svc.names.get(), "foo");
//! assert_eq!(svc.ages.get(), 42);
//! ```

mod builder;
pub mod cache;
mod catalog;
mod catalog_builder;
mod catalog_impl;
mod catalog_weak_ref;
mod errors;
mod injection_context;
mod lazy;
pub mod scopes;
pub mod specs;
mod typecast_builder;
pub mod utils;

pub use builder::*;
pub use catalog::Catalog;
pub use catalog_builder::CatalogBuilder;
pub(crate) use catalog_impl::*;
pub use catalog_weak_ref::*;
pub use dill_impl::*;
pub use errors::*;
pub use injection_context::*;
pub use lazy::Lazy;
pub use scopes::*;
pub use specs::*;
pub use typecast_builder::*;
