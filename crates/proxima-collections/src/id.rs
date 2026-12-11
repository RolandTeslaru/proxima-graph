//! Typed numbers: every id in ProximaDB is one, made with `id!`.
//!
//! An id's width is written once, in its `id!(Name(u32))`. `new` checks a value fits that width and panics with one
//! standard message if it doesn't; `try_new` is for the rare caller that handles a value too large itself.

/// A typed number: what every id in ProximaDB is.
pub trait Id: Copy + Eq + Ord + std::hash::Hash + std::fmt::Debug {
    /// Index 0.
    const ZERO: Self;

    /// The largest index this id can hold.
    const MAX: usize;

    /// The id for `index`, or `None` if it doesn't fit.
    fn try_new(index: usize) -> Option<Self>;

    fn index(self) -> usize;

    /// The id for `index`. Panics if it doesn't fit, naming the id and its limit.
    #[inline]
    fn new(index: usize) -> Self {
        let Some(id) = Self::try_new(index) else {
            too_large::<Self>(index)
        };

        id
    }

    /// The id after this one. Panics past `MAX`, like `new`.
    #[inline]
    fn next(self) -> Self {
        Self::new(self.index() + 1)
    }
}


/// Kept out of line so `new` stays small enough to inline everywhere.
#[cold]
#[inline(never)]
fn too_large<I: Id>(index: usize) -> ! {
    panic!(
        "{index} doesn't fit in {}: its largest is {}",
        std::any::type_name::<I>(),
        I::MAX
    )
}


/// Defines an id type: `id!(/// docs \n LinkId(u32));`.
#[macro_export]
macro_rules! id {
    ($(#[$doc:meta])* $name:ident($repr:ty)) => {
        $(#[$doc])*
        #[repr(transparent)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name($repr);

        // Safety: a transparent wrapper of a plain integer has no padding, and every bit pattern is a valid value,
        // so its bytes can be read and written directly (to disk, in bulk).
        unsafe impl $crate::bytemuck::Zeroable for $name {}
        unsafe impl $crate::bytemuck::Pod for $name {}

        // `$crate` so the trait resolves from any crate that uses the macro.
        impl $crate::id::Id for $name {
            const ZERO: Self = Self(0);

            const MAX: usize = <$repr>::MAX as usize;

            #[inline]
            fn try_new(index: usize) -> Option<Self> {
                <$repr>::try_from(index).ok().map(Self)
            }

            #[inline]
            fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}
