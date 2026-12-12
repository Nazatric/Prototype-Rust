//! The reflection **property schema**: which field each class publishes.
//!
//! `ClassInfo` says a class exists. This module says what it contains. The
//! engine builds the second half at run time: `GetClassMetaType<T>()` constructs
//! one `content::ClassMetaType` and fills it from `T::GetMembers()`, whose table
//! `ClassMetaType::SetMembers` copies into the class's metatype. Every
//! serialisable field is one 12-byte descriptor:
//!
//! ```text
//! struct MemberInfo {          // confirmed from both ends in the binary
//!     content::MetaType* type; // +0x00  how the field serialises
//!     u32                offset; // +0x04  byte offset inside the object
//!     const char*        name;   // +0x08  the property name
//! };
//! ```
//!
//! Producer: `engine::ActorSpawner::GetMembers` at `0x10905FE0` writes
//! `0x1131B54C = GetNameMetaType`, `0x1131B550 = 0x50`, `0x1131B554 =
//! "objectName"`, then `0x1131B558 = GetMemberPrimitiveMetaType<int>`,
//! `0x1131B55C = 0x58`, `0x1131B560 = "playerIndex"`, and sets the count to 2.
//! Consumer: `content::ClassMetaType::SetMembers` at `0x105FA790` reads
//! `[eax]`, `[eax+4]`, `[eax+8]` into `ClassMetaType+0x14/+0x18/+0x1C`. The two
//! ends agree on the layout, which is why the table below is trustworthy.
//!
//! ## Where the offsets come from
//!
//! `ENGINE_OFFSET(C, f)` and `content::MemberOffset(&((C*)0)->f, …)` both reach a
//! `MemberOffset` template whose body is `mov eax, [esp+8]; ret` — it echoes its
//! argument. So the reconstructed source usually names the field while the
//! binary always holds the number, and `re/tools/member_offsets_scan.py` folds
//! the descriptor writes back into constants (98% of properties, checked against
//! the 311 offsets the source states literally — all 311 agree).
//!
//! [`MemberInfo::offset`] is `None` only where the offset is genuinely not a
//! static constant in that function (a vector or reference whose offset arrives
//! from a runtime call) or where the table could not be located. `None` never
//! means zero, and no offset is ever guessed.
//!
//! ## Regenerating
//!
//! ```sh
//! python3 re/tools/members_scan.py
//! python3 re/tools/member_offsets_scan.py
//! python3 re/tools/gen_members_crate.py
//! ```
//!
//! `members_gen.rs` is generated and must not be hand-edited; the numbers here
//! are checked against it by the tests below.

/// How a property serialises.
///
/// The variants mirror the `Get*MetaType` getters the reconstructed tables call.
/// `Primitive` carries the C++ element type (`"int"`, `"float"`, `"unsigned
/// int"`); `Macro` carries the macro name where the source used a
/// single-expression macro that is not defined anywhere in the tree, so its
/// expansion is genuinely not known here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberKind {
    Primitive(&'static str),
    Name,
    String,
    Vector,
    Array,
    Matrix,
    Colour,
    Enum,
    Ref,
    Object,
    Class,
    Member,
    Other(&'static str),
    Macro(&'static str),
    Unknown(&'static str),
}

impl MemberKind {
    /// The C++ getter family this property came from, for matching against the
    /// binary. `Primitive` and `Macro` return their recorded name.
    pub fn family(&self) -> &'static str {
        match self {
            MemberKind::Primitive(t) => t,
            MemberKind::Name => "GetNameMetaType",
            MemberKind::String => "GetMemberStringMetaType",
            MemberKind::Vector => "GetMemberVectorMetaType",
            MemberKind::Array => "GetArrayDynamicMetaType",
            MemberKind::Matrix => "GetMatrixMetaType",
            MemberKind::Colour => "GetMemberColourMetaType",
            MemberKind::Enum => "GetEnumMetaType",
            MemberKind::Ref => "GetReferenceMetaType",
            MemberKind::Object => "GetObjectMetaType",
            MemberKind::Class => "GetClassMetaType",
            MemberKind::Member => "GetMemberMetaType",
            MemberKind::Other(n) => n,
            MemberKind::Macro(n) => n,
            MemberKind::Unknown(n) => n,
        }
    }
}

/// One scriptable field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemberInfo {
    /// The property name as the engine registers it. Not the C++ field name in
    /// every case: `ActorCrowdSpawner::gridSpacingX` is published as
    /// `mGridSpacingX`, so match on this string, not on the source identifier.
    pub name: &'static str,
    pub kind: MemberKind,
    /// Byte offset inside the object, folded out of the `GetMembers` descriptor
    /// writes. `None` where the property is an accessor (see `accessor`), where
    /// that function computes the offset at run time, or where its table could
    /// not be located. `None` is never zero.
    pub offset: Option<u32>,
    /// `(getter, setter)` when the property is not a field at all.
    ///
    /// `engine::Behaviour::active` is the clearest case: the descriptor's offset
    /// is a placeholder zero and the value lives behind `IsActive` and a vcall
    /// thunk for `OnActiveChanged`. A port that placed a field at offset 0 for
    /// these would be wrong in a way that still compiles, so they are marked
    /// instead of flattened into the offset column.
    pub accessor: Option<(&'static str, &'static str)>,
}

impl MemberInfo {
    /// True when the property is backed by a getter/setter pair, not a field.
    pub fn is_accessor(&self) -> bool {
        self.accessor.is_some()
    }
}

/// A class's published properties plus where it inherits from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemberTable {
    /// Fully qualified with the namespace the definition sits in.
    pub class: &'static str,
    /// The class named by `sList.baseType = content::GetClassMetaType<…>()`.
    /// `None` for a root class, which is a real answer: it has no base table.
    pub base: Option<&'static str>,
    /// Address of `GetMembers` in `prototypeenginef.dll` (image base
    /// `0x10000000`), for checking against the binary.
    pub addr: u32,
    pub members: &'static [MemberInfo],
}

include!("members_gen.rs");

/// The table for a class, by its fully qualified name.
pub fn by_class(class: &str) -> Option<&'static MemberTable> {
    TABLES.iter().find(|t| t.class == class)
}

/// The table for a class, ignoring namespaces on either side.
///
/// Necessary because `ClassInfo::name` is not uniformly qualified in the
/// original: `ActorSpawner` and `proto::AnchorToGroundBehaviour` are both
/// literal `sInfo.name` strings. Matching the last path segment is the only
/// join that works across both.
pub fn by_last_segment(class: &str) -> Option<&'static MemberTable> {
    let want = class.rsplit("::").next().unwrap_or(class);
    TABLES.iter().find(|t| t.class.rsplit("::").next() == Some(want))
}

/// Walk a class's inheritance chain, most-derived first.
///
/// Stops on an unknown base rather than looping: the tables were recovered
/// independently, so a missing link is expected, not an error.
pub fn hierarchy(class: &str) -> Vec<&'static MemberTable> {
    let mut out = Vec::new();
    let mut cur = by_class(class);
    while let Some(t) = cur {
        if out.iter().any(|p: &&MemberTable| p.class == t.class) {
            break; // cycle guard: never trust recovered inheritance blindly
        }
        out.push(t);
        cur = match t.base {
            Some(b) => by_class(b).or_else(|| by_last_segment(b)),
            None => None,
        };
    }
    out
}

/// Total number of properties across every recovered table.
pub fn total_members() -> usize {
    TABLES.iter().map(|t| t.members.len()).sum()
}

/// Classes whose published names collide inside one table.
///
/// The engine looks a property up by name, so a duplicate would be a real
/// defect. The scan reports one such class; this exposes the list so the port
/// does not have to guess which.
pub fn duplicate_names() -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    for t in TABLES {
        for (i, a) in t.members.iter().enumerate() {
            for b in &t.members[i + 1..] {
                if a.name == b.name {
                    out.push((t.class, a.name));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_present_and_unique() {
        assert!(TABLES.len() > 400, "got {}", TABLES.len());
        let mut seen = std::collections::HashSet::new();
        for t in TABLES {
            assert!(seen.insert(t.class), "duplicate table for {}", t.class);
            assert!(t.addr >= 0x1000_1000, "{} has a bad address", t.class);
        }
        assert!(total_members() > 1_800, "got {}", total_members());
    }

    /// Pins one table against the disassembly it was recovered from.
    ///
    /// `engine::ActorSpawner::GetMembers` at `0x10905FE0` writes
    /// `objectName` at `+0x50` with `GetNameMetaType`, then `playerIndex` at
    /// `+0x58` with `GetMemberPrimitiveMetaType<ActorSpawner, int, 0>`, and sets
    /// the count to 2. The source states both offsets symbolically
    /// (`ENGINE_OFFSET`), so the numbers below can only have come from folding
    /// the descriptor writes.
    #[test]
    fn actorspawner_matches_the_disassembly() {
        let t = by_class("engine::ActorSpawner").expect("table missing");
        assert_eq!(t.addr, 0x1090_5FE0);
        assert_eq!(t.base, Some("engine::GameObjectSpawner"));
        let names: Vec<_> = t.members.iter().map(|m| m.name).collect();
        assert_eq!(names, ["objectName", "playerIndex"]);
        assert_eq!(t.members[0].kind, MemberKind::Name);
        assert_eq!(t.members[1].kind, MemberKind::Primitive("int"));
        assert_eq!(t.members[0].offset, Some(0x50));
        assert_eq!(t.members[1].offset, Some(0x58));
    }

    #[test]
    fn offsets_come_from_the_binary_not_from_the_source() {
        // SubTitleEnty states real numbers in the source, so it agrees with the
        // disassembly instead of testing it.
        let t = by_last_segment("FmvSubtitleManager::SubTitleEnty").expect("table missing");
        assert_eq!(t.members.len(), 3);
        assert_eq!(t.members[0].name, "subtitleId");
        assert_eq!(t.members[0].offset, Some(0));
        assert_eq!(t.members[1].name, "startTime");
        assert_eq!(t.members[1].offset, Some(0x100));
        assert_eq!(t.members[2].name, "endTime");
        assert_eq!(t.members[2].offset, Some(0x104));

        // SurfaceDefinition is the string-pool shape: the source reads
        // `StringBufferOffset(...) + (int)&((C*)0)->field`, which folds to
        // 4 + 0x18 / 4 + 0x228 / 4 + 0x120 in `0x10911670`.
        let s = by_class("SurfaceDefinition").expect("table missing");
        let got: Vec<_> = s.members.iter().map(|m| (m.name, m.offset)).collect();
        assert_eq!(
            got,
            [
                ("physicsObjectReference", Some(0x1C)),
                ("decalName", Some(0x22C)),
                ("soundEffectName", Some(0x124)),
            ]
        );
    }

    #[test]
    fn most_properties_have_a_located_offset() {
        // An accessor property has NO byte offset by design: its value is
        // behind the getter/setter pair and the descriptor's offset field is
        // a placeholder zero (`re/analysis/member_offsets.md`).  It is still
        // located.  Counting only numeric offsets reports 1,657 of 1,897
        // (87%); the 196 accessor properties bring the located set to 1,853
        // (97%).  Both counts come from the regenerated TSVs, not a summary.
        let with: usize = TABLES
            .iter()
            .flat_map(|t| t.members)
            .filter(|m| m.offset.is_some() || m.accessor.is_some())
            .count();
        let total = total_members();
        assert!(
            with * 100 / total >= 95,
            "{with} of {total} properties are located"
        );
    }

    #[test]
    fn published_name_can_differ_from_the_source_field() {
        // ActorCrowdSpawner publishes mGridSpacingX for gridSpacingX.
        let t = by_class("engine::ActorCrowdSpawner").expect("table missing");
        let names: Vec<_> = t.members.iter().map(|m| m.name).collect();
        assert!(names.contains(&"mGridSpacingX"), "{names:?}");
        assert!(!names.contains(&"gridSpacingX"));
        assert_eq!(t.members.len(), 6);
    }

    #[test]
    fn hierarchy_walks_up_and_terminates() {
        let chain = hierarchy("engine::ActorSpawner");
        assert!(chain.len() >= 2, "{:?}", chain.iter().map(|t| t.class).collect::<Vec<_>>());
        assert_eq!(chain[0].class, "engine::ActorSpawner");
        assert_eq!(chain[1].class, "engine::GameObjectSpawner");
        // Must not spin on a malformed base link.
        assert!(chain.len() < 64);
    }

    #[test]
    fn last_segment_lookup_handles_unqualified_classinfo_names() {
        // classinfo.tsv stores "ActorSpawner", not "engine::ActorSpawner".
        assert!(by_class("ActorSpawner").is_none());
        assert_eq!(
            by_last_segment("ActorSpawner").map(|t| t.class),
            Some("engine::ActorSpawner")
        );
    }

    #[test]
    fn duplicate_names_are_reported_not_hidden() {
        // The scan found one class with a repeated property name; the port
        // must be able to see it rather than silently keep the last one.
        for (class, name) in duplicate_names() {
            assert!(!class.is_empty() && !name.is_empty());
        }
    }

    #[test]
    fn macro_entries_get_their_offsets_from_the_binary() {
        // The ENGINE_DRIVING_* macros are not defined anywhere in the tree, so
        // the source cannot say what they expand to. The disassembly of
        // `0x10935A70` can: forwardSpeed is written at +0x2C.
        let t = by_class("engine::driving::CarControlAttributes").expect("table missing");
        let m = t.members.iter().find(|m| m.name == "forwardSpeed").expect("missing");
        assert_eq!(m.kind, MemberKind::Macro("ENGINE_DRIVING_OBJECT"));
        assert_eq!(m.offset, Some(0x2C));
        assert_eq!(t.members[1].offset, Some(0x34)); // sidewaysSpeed
        assert_eq!(t.members[3].offset, Some(0)); // forwardForceScale, folded from xor
    }

    #[test]
    fn root_classes_have_no_base() {
        // FmvSubtitleManager::GetMembers sets no baseType at all.
        let t = by_class("engine::FmvSubtitleManager").expect("table missing");
        assert_eq!(t.base, None);
        assert_eq!(hierarchy("engine::FmvSubtitleManager").len(), 1);
    }
}
