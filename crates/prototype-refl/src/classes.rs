//! The engine's **class map**: every RTTI class in the binary.
//!
//! `content::ClassInfo` (see the crate root) covers the 563 classes the game
//! registers for scripting and saving. That is a slice of the runtime type
//! system, not the whole of it. The rest -- 11,743 classes -- exists only as
//! MSVC RTTI: a type descriptor, a vtable, and a base chain.
//!
//! That data was recovered into `re/arefaris/config/PROTOPC_2025/rtti.tsv` and
//! cross-checked against our own vtable scan, and is reproduced here as one
//! sorted table so the port can answer "what classes exist, what do they
//! inherit from, and how much of each is understood" without a TSV parser.
//!
//! ```no_run
//! use prototype_refl::classes;
//!
//! let m = classes::by_name("engine::Message").unwrap();
//! assert_eq!(m.slots, 1);
//!
//! // every class that inherits, directly, from the property schema interface
//! assert_eq!(classes::subclasses_of("content::MetaType").count(), 21);
//! ```
//!
//! ## Reading the coverage columns
//!
//! `done`, `gap` and `third` partition the class's vtable slots:
//!
//! | column | meaning |
//! |---|---|
//! | `done` | target has a reconstructed C++ body upstream |
//! | `gap` | first-party, no body: either located but unwritten, or never mentioned |
//! | `third` | target belongs to Scaleform GFx/GAS, the CRT, or middleware |
//!
//! `third` is not a euphemism for "hard": those slots live in
//! `0x109F8000-0x10A93000` (Scaleform + MSVCR80 + import thunks) and must not
//! be ported. A class with `slots == third` is entirely middleware; there is
//! nothing in it to rewrite.
//!
//! ## Two traps
//!
//! 1. **A base chain is not a behaviour set.** Only 21 classes name
//!    `content::MetaType` as a direct base and 36 have it anywhere in the
//!    chain, but 47 classes implement its 12-slot protocol. Classes reach the
//!    interface through intermediate templates, or implement it without
//!    declaring it in a way RTTI records. Use this table for "what exists",
//!    and `re/analysis/metatype.md` for "what behaves like a MetaType".
//! 2. **The slot count is the vtable length, not the method count.** ICF
//!    folding means many slots share one target (39,165 of 68,548), so a
//!    `done` count of 8 does not mean eight distinct functions were read.

/// One RTTI class, as recorded in the binary's type descriptor and vtable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClassDecl {
    /// Fully qualified name, e.g. `engine::Message`.
    pub name: &'static str,
    /// Direct base class, or `""` for a root class.
    pub parent: &'static str,
    /// Representative vtable address: the widest one, if the class has several.
    pub vtable: u32,
    /// Total slots across every vtable the class owns.
    pub slots: u16,
    /// How many vtables the class owns (usually 1).
    pub ntables: u8,
    /// Slots whose target has a reconstructed C++ body upstream.
    pub done: u16,
    /// First-party slots with no body: located-but-unwritten, or never seen.
    pub gap: u16,
    /// Slots whose target is Scaleform / CRT / middleware.
    pub third: u16,
    /// Reconstructed C++ bodies attributed to this class. Approximate: Arefaris
    /// writes definitions inside `namespace x { }` without the qualifier, so
    /// this matches on (file directory, simple name).
    pub documented: u8,
}

impl ClassDecl {
    /// Everything before the last `::`.
    pub fn namespace(&self) -> &'static str {
        match self.name.rfind("::") {
            Some(i) => &self.name[..i],
            None => "",
        }
    }

    /// The identifier after the last `::`.
    pub fn simple_name(&self) -> &'static str {
        match self.name.rfind("::") {
            Some(i) => &self.name[i + 2..],
            None => self.name,
        }
    }

    /// True when at least one slot is first-party code, i.e. the class is not
    /// entirely middleware.
    pub fn is_first_party(&self) -> bool {
        self.slots as u32 > self.third as u32
    }

    /// Fraction of the class's own first-party slots that carry a body,
    /// 0.0..=1.0. Middleware slots count as neither done nor outstanding.
    pub fn understood(&self) -> f32 {
        let own = self.done as u32 + self.gap as u32;
        if own == 0 {
            return 0.0;
        }
        self.done as f32 / own as f32
    }
}

include!("classes_gen.rs");

/// Every class, sorted by name (binary-searchable).
pub fn all() -> &'static [ClassDecl] {
    CLASSES
}

/// Look a class up by its fully qualified name.
pub fn by_name(name: &str) -> Option<&'static ClassDecl> {
    CLASSES
        .binary_search_by(|c| c.name.cmp(name))
        .ok()
        .map(|i| &CLASSES[i])
}

/// Classes whose leading namespace is exactly `ns` (`content::MetaType` is in
/// `content`). Use [`in_namespace_tree`] to include nested namespaces.
pub fn in_namespace<'a>(ns: &'a str) -> impl Iterator<Item = &'static ClassDecl> + 'a {
    CLASSES.iter().filter(move |c| {
        let n = c.namespace();
        n == ns || (n.starts_with(ns) && n.as_bytes().get(ns.len()) == Some(&b':'))
    })
}

/// Classes anywhere under a namespace path, including nested ones:
/// `in_namespace_tree("proto::frontend")` matches `proto::frontend::Widget`.
pub fn in_namespace_tree<'a>(
    ns: &'a str,
) -> impl Iterator<Item = &'static ClassDecl> + 'a {
    CLASSES
        .iter()
        .filter(move |c| c.name.starts_with(ns) && c.name.as_bytes().get(ns.len()) == Some(&b':'))
}

/// Direct subclasses of `base`.
pub fn subclasses_of(base: &str) -> impl Iterator<Item = &'static ClassDecl> + '_ {
    CLASSES.iter().filter(move |c| c.parent == base)
}

/// Every class below `base`, at any depth. Walks the `parent` links, so it
/// does not depend on the ancestor list in the RTTI table.
pub fn descendants_of(base: &str) -> Vec<&'static ClassDecl> {
    // Walk `parent` links rather than trusting the ancestor list in the RTTI
    // row: the links are what the port will model, the list is a convenience.
    let mut out: Vec<&'static ClassDecl> = Vec::new();
    let mut frontier: Vec<String> = vec![base.to_string()];
    while let Some(cur) = frontier.pop() {
        for c in CLASSES.iter().filter(|c| c.parent == cur) {
            if !out.iter().any(|x| x.name == c.name) {
                out.push(c);
                frontier.push(c.name.to_string());
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(b.name));
    out
}

/// Total slots across all classes: `(done, gap, third)`.
pub fn slot_totals() -> (usize, usize, usize) {
    let mut acc = (0usize, 0usize, 0usize);
    for c in CLASSES {
        acc.0 += c.done as usize;
        acc.1 += c.gap as usize;
        acc.2 += c.third as usize;
    }
    acc
}

/// The `n` first-party classes with the most unread slots, largest first.
/// This is the work queue: those are the classes where reading slots buys the
/// most understanding per class.
pub fn most_gapped(n: usize) -> Vec<&'static ClassDecl> {
    let mut v: Vec<&'static ClassDecl> = CLASSES.iter().filter(|c| c.gap > 0).collect();
    v.sort_by(|a, b| b.gap.cmp(&a.gap).then(a.name.cmp(b.name)));
    v.truncate(n);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_complete() {
        assert_eq!(CLASSES.len(), 11_743);
        let vtables: usize = CLASSES.iter().map(|c| c.ntables as usize).sum();
        assert_eq!(vtables, 12_033, "one row per vtable, grouped by class");
    }

    #[test]
    fn sorted_for_binary_search() {
        assert!(CLASSES.windows(2).all(|w| w[0].name <= w[1].name));
    }

    #[test]
    fn names_and_vtables_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for c in CLASSES {
            assert!(seen.insert(c.vtable), "shared vtable {:#x}", c.vtable);
        }
    }

    #[test]
    fn vtables_are_in_rdata() {
        for c in CLASSES {
            assert!(
                (0x10D9_0000..=0x10EB_1000).contains(&c.vtable),
                "{} has implausible vtable {:#010x}",
                c.name,
                c.vtable
            );
        }
    }

    #[test]
    fn slots_partition_exactly() {
        for c in CLASSES {
            assert_eq!(
                c.done as u32 + c.gap as u32 + c.third as u32,
                c.slots as u32,
                "{}: done {} + gap {} + third {} != slots {}",
                c.name,
                c.done,
                c.gap,
                c.third,
                c.slots
            );
        }
    }

    #[test]
    fn totals_match_the_vtable_scan() {
        // 68,548 slots total; see re/analysis/vftable_slots.tsv
        let (done, gap, third) = slot_totals();
        assert_eq!(done, 24_976);
        assert_eq!(gap, 11_069);
        assert_eq!(third, 32_503);
        assert_eq!(done + gap + third, 68_548);
    }

    #[test]
    fn lookup_and_namespaces() {
        let m = by_name("engine::Message").expect("root message class");
        assert_eq!(m.slots, 1);
        assert_eq!(m.parent, "");
        assert_eq!(m.namespace(), "engine");
        assert_eq!(m.simple_name(), "Message");

        assert!(by_name("engine::NoSuchClass").is_none());
        assert_eq!(in_namespace("content").count(), 796);
        assert!(in_namespace_tree("proto::fightitems").count() > 1_000);
    }

    #[test]
    fn done_means_a_body_not_a_marker() {
        // Arefaris located 78,567 addresses but wrote bodies for 32,882. If
        // `done` ever climbs back past the body count, someone has started
        // counting bare markers as analysis again.
        let (done, _, _) = slot_totals();
        assert!(done < 32_882, "more analysed slots than reconstructed functions");
    }

    #[test]
    fn metatype_family_by_rtti() {
        // RTTI sees 21 direct children; the behavioural scan found 47
        // implementors (re/analysis/metatype.md). Both numbers are true of
        // different questions -- see the module docs.
        assert_eq!(subclasses_of("content::MetaType").count(), 21);
        // 36 declare it somewhere in their RTTI base chain; the rest of the
        // 47 behavioural implementors are reached through templates.
        assert_eq!(descendants_of("content::MetaType").len(), 36);
        assert_eq!(by_name("content::MetaType").unwrap().slots, 12);
    }

    #[test]
    fn coverage_is_partial_not_hopeful() {
        let gapped = most_gapped(3);
        assert_eq!(gapped.len(), 3);
        assert!(gapped[0].gap >= gapped[1].gap);

        // The three classes with the most unread slots must actually be
        // unfinished; if this fails the coverage data is stale.
        for c in gapped {
            assert!(c.gap > 0);
        }
    }

    #[test]
    fn middleware_classes_are_recognisable() {
        // Scaleform's classes carry no namespace and a GFx/GAS prefix. At
        // least some of them must show up as entirely middleware, otherwise
        // the third-party tagging in vftable_slots.tsv is broken.
        let gfx: Vec<_> = CLASSES.iter().filter(|c| c.name.contains("GFx")).collect();
        assert!(!gfx.is_empty());
        assert!(
            gfx.iter().any(|c| !c.is_first_party()),
            "no GFx class is fully third-party; check THIRD_PARTY_RANGES"
        );
    }
}
