//! Node memory layout and pointer arithmetic for 256-byte B+ tree nodes.
//!
//! Two node types share the same 256-byte allocation (alignment padding omitted):
//! - **Leaf**: [Header 8B][keys: K × LEAF_CAP][values: V × LEAF_CAP][prev: u32][next: u32]
//! - **Internal**: [Header 8B][keys: K × INTERNAL_CAP][children: u32 × (INTERNAL_CAP + 1)]

use std::marker::PhantomData;

/// Size of each node in bytes (4 cache lines on x86-64).
pub const NODE_SIZE: usize = 256;

/// Index into the arena. u32 supports ~4 billion nodes.
pub type NodeIdx = u32;

/// Sentinel value for "no node".
pub const NO_NODE: NodeIdx = u32::MAX;

/// Node header, shared by leaf and internal nodes.
/// Stored at the start of every 256-byte node block.
#[repr(C)]
pub struct NodeHeader {
    /// Number of keys currently in this node.
    pub len: u16,
    /// Bit 0: is_leaf. Remaining bits reserved.
    pub flags: u16,
    /// Parent node index (NO_NODE for root).
    pub parent: NodeIdx,
}

const HEADER_SIZE: usize = std::mem::size_of::<NodeHeader>();
const _: () = assert!(HEADER_SIZE == 8, "NodeHeader must be exactly 8 bytes");

/// Leaf chain pointers stored at the end of a leaf node.
const LEAF_LINK_SIZE: usize = 2 * std::mem::size_of::<NodeIdx>(); // prev + next = 8 bytes

impl NodeHeader {
    pub const IS_LEAF: u16 = 1;

    #[inline(always)]
    pub fn is_leaf(&self) -> bool {
        self.flags & Self::IS_LEAF != 0
    }
}

/// Compile-time layout information for nodes parameterized by K and V.
pub struct NodeLayout<K, V> {
    _marker: PhantomData<(K, V)>,
}

impl<K, V> NodeLayout<K, V> {
    const KEYS_OFFSET: usize = HEADER_SIZE.next_multiple_of(align_of::<K>());

    // Return (key capacity, second array offset). Reserve links or the extra
    // child first. Since each T occupies a multiple of its alignment, rounding
    // the usable end down leaves room to round the start of the T array up.
    const fn layout<T>(reserved: usize) -> (usize, usize) {
        let end = NODE_SIZE - reserved;
        let aligned_end = end - end % align_of::<T>();
        let Some(available) = aligned_end.checked_sub(Self::KEYS_OFFSET) else {
            return (0, 0);
        };
        let cap = match available.checked_div(size_of::<K>() + size_of::<T>()) {
            Some(n) => n,
            None => 128, // Both arrays contain only ZSTs.
        };
        let keys_end = Self::KEYS_OFFSET + cap * size_of::<K>();
        (cap, keys_end.next_multiple_of(align_of::<T>()))
    }

    const LEAF: (usize, usize) = Self::layout::<V>(LEAF_LINK_SIZE);
    const INTERNAL: (usize, usize) = Self::layout::<NodeIdx>(size_of::<NodeIdx>());

    pub const LEAF_CAP: usize = Self::LEAF.0;
    pub const INTERNAL_CAP: usize = Self::INTERNAL.0;

    // Compile-time assertions
    const _ASSERT_LEAF: () = assert!(
        Self::LEAF_CAP >= 1,
        "K + V too large for 256-byte leaf node. Consider using Box<V>."
    );
    const _ASSERT_INTERNAL: () = assert!(
        Self::INTERNAL_CAP >= 2,
        "K too large for 256-byte internal node. Consider using Box<K>."
    );

    /// Force compile-time assertion evaluation.
    #[inline(always)]
    #[allow(clippy::manual_checked_ops, path_statements)]
    pub fn assert_capacities() {
        Self::_ASSERT_LEAF;
        Self::_ASSERT_INTERNAL;
    }

    // ── Leaf pointer arithmetic ─────────────────────────────────────

    /// Pointer to the i-th key in a leaf node.
    #[inline(always)]
    pub unsafe fn leaf_key_ptr(node: *mut u8, idx: usize) -> *mut K {
        unsafe {
            debug_assert!(idx < Self::LEAF_CAP);
            node.add(Self::KEYS_OFFSET + idx * size_of::<K>())
                .cast::<K>()
        }
    }

    /// Pointer to the i-th value in a leaf node.
    #[inline(always)]
    pub unsafe fn leaf_val_ptr(node: *mut u8, idx: usize) -> *mut V {
        unsafe {
            debug_assert!(idx < Self::LEAF_CAP);
            node.add(Self::LEAF.1 + idx * size_of::<V>()).cast::<V>()
        }
    }

    /// Pointer to the `prev` leaf link.
    #[inline(always)]
    pub unsafe fn leaf_prev_ptr(node: *mut u8) -> *mut NodeIdx {
        unsafe { node.add(NODE_SIZE - LEAF_LINK_SIZE).cast::<NodeIdx>() }
    }

    /// Pointer to the `next` leaf link.
    #[inline(always)]
    pub unsafe fn leaf_next_ptr(node: *mut u8) -> *mut NodeIdx {
        unsafe {
            node.add(NODE_SIZE - std::mem::size_of::<NodeIdx>())
                .cast::<NodeIdx>()
        }
    }

    // ── Internal pointer arithmetic ─────────────────────────────────

    /// Pointer to the i-th key in an internal node.
    #[inline(always)]
    pub unsafe fn internal_key_ptr(node: *mut u8, idx: usize) -> *mut K {
        unsafe {
            debug_assert!(idx < Self::INTERNAL_CAP);
            node.add(Self::KEYS_OFFSET + idx * size_of::<K>())
                .cast::<K>()
        }
    }

    /// Pointer to the i-th child in an internal node.
    /// Internal nodes have INTERNAL_CAP + 1 children (one more than keys).
    #[inline(always)]
    pub unsafe fn internal_child_ptr(node: *mut u8, idx: usize) -> *mut NodeIdx {
        unsafe {
            debug_assert!(idx <= Self::INTERNAL_CAP);
            node.add(Self::INTERNAL.1 + idx * size_of::<NodeIdx>())
                .cast::<NodeIdx>()
        }
    }

    // ── Header access ───────────────────────────────────────────────

    /// Read the header from a node.
    #[inline(always)]
    pub unsafe fn header(node: *const u8) -> &'static NodeHeader {
        unsafe { &*node.cast::<NodeHeader>() }
    }

    /// Mutable header access.
    #[inline(always)]
    pub unsafe fn header_mut(node: *mut u8) -> &'static mut NodeHeader {
        unsafe { &mut *node.cast::<NodeHeader>() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_u64_u64() {
        // K=8, V=8: (248 - 8) / 16 = 15 leaf, (248 - 4) / 12 = 20 internal
        assert_eq!(NodeLayout::<u64, u64>::LEAF_CAP, 15);
        assert_eq!(NodeLayout::<u64, u64>::INTERNAL_CAP, 20);
    }

    #[test]
    fn capacity_u32_u32() {
        // K=4, V=4: (248 - 8) / 8 = 30 leaf, (248 - 4) / 8 = 30 internal
        assert_eq!(NodeLayout::<u32, u32>::LEAF_CAP, 30);
        assert_eq!(NodeLayout::<u32, u32>::INTERNAL_CAP, 30);
    }

    #[test]
    fn capacity_string_string() {
        // K=24, V=24: (248 - 8) / 48 = 5 leaf, (248 - 4) / 28 = 8 internal
        assert_eq!(NodeLayout::<String, String>::LEAF_CAP, 5);
        assert_eq!(NodeLayout::<String, String>::INTERNAL_CAP, 8);
    }

    #[test]
    fn capacity_u64_u128() {
        // Ten pairs leave no room to align the values on 16-byte boundaries.
        let expected = if align_of::<u128>() == 16 { 9 } else { 10 };
        assert_eq!(NodeLayout::<u64, u128>::LEAF_CAP, expected);
        assert_eq!(NodeLayout::<u64, u128>::INTERNAL_CAP, 20);
    }

    #[test]
    fn capacity_u8_u8() {
        // K=1, V=1: (248 - 8) / 2 = 120 leaf, (248 - 4) / 5 = 48 internal
        assert_eq!(NodeLayout::<u8, u8>::LEAF_CAP, 120);
        assert_eq!(NodeLayout::<u8, u8>::INTERNAL_CAP, 48);
    }

    #[test]
    fn header_size() {
        assert_eq!(std::mem::size_of::<NodeHeader>(), 8);
    }

    #[test]
    fn leaf_layout_fits_in_node() {
        fn check<K, V>() {
            let (cap, offset) = NodeLayout::<K, V>::LEAF;
            assert!(offset >= NodeLayout::<K, V>::KEYS_OFFSET + cap * size_of::<K>());
            assert_eq!(offset % align_of::<V>(), 0);
            assert!(offset + cap * size_of::<V>() <= NODE_SIZE - LEAF_LINK_SIZE);
        }
        check::<u64, u64>();
        check::<u8, u64>();
        check::<u64, u128>();
        check::<(), ()>();
    }

    #[test]
    fn internal_layout_fits_in_node() {
        type L = NodeLayout<[u8; 3], u64>;
        let (cap, offset) = L::INTERNAL;
        assert!(offset >= L::KEYS_OFFSET + cap * 3);
        assert_eq!(offset % align_of::<NodeIdx>(), 0);
        let children_end = offset + (cap + 1) * size_of::<NodeIdx>();
        assert!(
            children_end <= NODE_SIZE,
            "internal layout overflows: {children_end} > {NODE_SIZE}"
        );
    }
}
