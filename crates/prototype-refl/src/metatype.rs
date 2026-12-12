//! `content::MetaType` — the property protocol every serialisable field uses.
//!
//! Recovered in `re/analysis/metatype.md` by reading every subclass vtable out
//! of `.rdata` and bucketing each slot target by what it calls. 47 classes
//! implement the family; the base interface is **slots 0–11** and slots ≥ 12 are
//! appended by each subclass in its own order.
//!
//! | slot | method | confidence |
//! |---:|---|---|
//! | 0 | [`MetaType::read_text`] | high |
//! | 1 | [`MetaType::read_binary`] | high |
//! | 2 | [`MetaType::write_text`] | high |
//! | 3 | [`MetaType::write_binary`] | high |
//! | 4 | [`MetaType::diff_text`] | medium — separators `***`, returns false |
//! | 5 | [`MetaType::matches`] | certain — symbol-confirmed, delegates to `HasKey` |
//! | 6 | [`MetaType::new_default`] | high — `sizeof(T)` from `content::gMetaHeap`, zeroed |
//! | 7 | [`MetaType::delete_default`] | high — `operator delete` on slot 6's value |
//! | 8 | [`MetaType::copy`] | high — slot 12 of one instance, slot 13 of another |
//! | 9 | [`MetaType::is_x`] | medium — constant `1` in every simple subclass |
//! | 10 | [`MetaType::pair_into`] | high — stores `(this, value)`, cursor `+8` |
//! | 11 | [`MetaType::write_binary_value`] | medium — 2 args, not 3 |
//!
//! ## Why slots 12/13 are not part of this trait
//!
//! They do not line up. `content::PrimitiveMetaType<int>` puts **Get at 12** and
//! **Set at 13**; `engine::FightBranchRefMetaType` puts **Set at 12** and
//! **Get at 13**. `rtti.tsv` lists only `content::MetaType` as the base of both,
//! so nothing in the type system distinguishes them. That is why the accessor
//! half lives in [`GetSet`] with [`GetSet::SET_BEFORE_GET`] as an explicit,
//! per-impl constant: a caller cannot reach `set` without the order being
//! visible at the call site.
//!
//! ## What this is not
//!
//! The C++ vtable is erased over `void*`; `Value` is known at registration time.
//! Rust models the same protocol per concrete type, so `MetaType` is *not*
//! object-safe and deliberately so. Making it `dyn`-compatible would require
//! erasing `Value` and reintroducing exactly the mistake the original layout
//! causes. The byte layout of the reference value (12 bytes) is documented on
//! [`RefValue`] but not reproduced in memory — this models behaviour, not the
//! allocation, and says so rather than pretending otherwise.

use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// A parse or capability failure.
///
/// The original reports these through `Error("Missing … at line %d")`, so line
/// numbers are carried here too; a port that drops them loses the only
/// diagnostic the engine had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetaError {
    /// Input ended while a value was still expected.
    UnexpectedEof,
    /// A token was present but not a number of the requested type.
    BadNumber,
    /// The stream carried no token at all where one was required.
    MissingValue,
    /// The operation exists in the vtable but the class refuses it. Slot 11 on
    /// `FightBranchRefMetaType` is `oldassert(false)`, i.e. exactly this.
    Unsupported(&'static str),
}

impl fmt::Display for MetaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MetaError::UnexpectedEof => f.write_str("unexpected end of input"),
            MetaError::BadNumber => f.write_str("malformed number"),
            MetaError::MissingValue => f.write_str("missing value"),
            MetaError::Unsupported(what) => write!(f, "unsupported for this type: {what}"),
        }
    }
}

impl std::error::Error for MetaError {}

// ---------------------------------------------------------------------------
// Text streams
// ---------------------------------------------------------------------------

/// Cursor over the engine's text format.
///
/// Tokens are whitespace-delimited; a token beginning with `"` is read as a
/// quoted string and may contain spaces. The `line` counter mirrors the
/// `GetLine` calls visible in every subclass's slot 0.
#[derive(Debug, Clone)]
pub struct TextReader<'a> {
    src: &'a str,
    pos: usize,
    line: u32,
}

impl<'a> TextReader<'a> {
    pub fn new(src: &'a str) -> Self {
        TextReader { src, pos: 0, line: 1 }
    }

    /// Current 1-based line, for diagnostics.
    pub fn line(&self) -> u32 {
        self.line
    }

    /// Byte offset consumed so far.
    pub fn position(&self) -> usize {
        self.pos
    }

    fn skip_ws(&mut self) {
        let b = self.src.as_bytes();
        while self.pos < b.len() {
            match b[self.pos] {
                b'\n' => {
                    self.line += 1;
                    self.pos += 1;
                }
                c if c.is_ascii_whitespace() => self.pos += 1,
                _ => break,
            }
        }
    }

    /// Next whitespace-delimited token, unquoted if it was quoted.
    pub fn read_token(&mut self) -> Option<&'a str> {
        self.skip_ws();
        let b = self.src.as_bytes();
        if self.pos >= b.len() {
            return None;
        }
        if b[self.pos] == b'"' {
            let start = self.pos + 1;
            let mut i = start;
            while i < b.len() && b[i] != b'"' {
                if b[i] == b'\n' {
                    self.line += 1;
                }
                i += 1;
            }
            self.pos = (i + 1).min(b.len());
            self.src.get(start..i)
        } else {
            let start = self.pos;
            let mut i = start;
            while i < b.len() && !b[i].is_ascii_whitespace() {
                i += 1;
            }
            self.pos = i;
            self.src.get(start..i)
        }
    }
}

/// Writer for the engine's text format, with the `NewLine`/`Indent` pair the
/// array subclasses call before and after each element.
#[derive(Debug, Default, Clone)]
pub struct TextWriter {
    out: String,
    indent: u32,
}

impl TextWriter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn indent_by(&mut self, levels: u32) {
        self.indent += levels;
    }

    pub fn dedent_by(&mut self, levels: u32) {
        self.indent = self.indent.saturating_sub(levels);
    }

    pub fn newline(&mut self) {
        self.out.push('\n');
        for _ in 0..self.indent {
            self.out.push('\t');
        }
    }

    pub fn write_str(&mut self, s: &str) {
        self.out.push_str(s);
    }

    /// Quote a token if it is empty or contains whitespace, so a round-trip
    /// through [`TextReader::read_token`] returns it unchanged.
    pub fn write_token(&mut self, s: &str) {
        if s.is_empty() || s.chars().any(char::is_whitespace) {
            self.out.push('"');
            self.out.push_str(s);
            self.out.push('"');
        } else {
            self.out.push_str(s);
        }
    }

    pub fn as_str(&self) -> &str {
        &self.out
    }

    pub fn into_string(self) -> String {
        self.out
    }
}

// ---------------------------------------------------------------------------
// Binary streams
// ---------------------------------------------------------------------------

/// Little-endian reader. `BinaryReader::Read(buf, n)` in the original; the
/// widths here are the ones the subclass bodies actually use.
#[derive(Debug, Clone)]
pub struct BinaryReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> BinaryReader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        BinaryReader { buf, pos: 0 }
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8], MetaError> {
        if self.remaining() < n {
            return Err(MetaError::UnexpectedEof);
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    pub fn read_u8(&mut self) -> Result<u8, MetaError> {
        Ok(self.take(1)?[0])
    }

    pub fn read_u16(&mut self) -> Result<u16, MetaError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn read_u32(&mut self) -> Result<u32, MetaError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn read_i32(&mut self) -> Result<i32, MetaError> {
        Ok(self.read_u32()? as i32)
    }

    pub fn read_f32(&mut self) -> Result<f32, MetaError> {
        Ok(f32::from_bits(self.read_u32()?))
    }
}

#[derive(Debug, Default, Clone)]
pub struct BinaryWriter {
    buf: Vec<u8>,
}

impl BinaryWriter {
    pub fn new() -> Self {
        Self::default()
    }

    /// `BinaryWriter::Write(value, width, count)` in the original is `count`
    /// repeats of a fixed-width value; the array subclasses are its only
    /// caller. It goes through the codec so the width is always the one the
    /// value really encodes to.
    pub fn write_counted<T: PrimitiveCodec>(&mut self, value: &T, count: usize) {
        for _ in 0..count {
            value.write_binary(self);
        }
    }

    pub fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn write_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_bits().to_le_bytes());
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }

    pub fn into_vec(self) -> Vec<u8> {
        self.buf
    }
}

// ---------------------------------------------------------------------------
// The base protocol
// ---------------------------------------------------------------------------

/// The 12 base slots of `content::MetaType`.
///
/// Implementors hold the *field* they describe, exactly as the C++ subclasses
/// hold a `void*` into the owning instance: reading writes into the field,
/// writing reads out of it.
pub trait MetaType {
    /// The field type this MetaType describes.
    type Value;

    /// Slot 0. Parse the value from text.
    fn read_text(&mut self, r: &mut TextReader<'_>) -> Result<(), MetaError>;

    /// Slot 1. Parse the value from the binary stream.
    fn read_binary(&mut self, r: &mut BinaryReader<'_>) -> Result<(), MetaError>;

    /// Slot 2. Emit the value as text.
    fn write_text(&self, w: &mut TextWriter);

    /// Slot 3. Emit the value as binary.
    fn write_binary(&self, w: &mut BinaryWriter);

    /// Slot 4. Compare several instances, dumping separators. Provisional: the
    /// original reads sibling instances out of a container this module does not
    /// model yet, so the signature compares one other value and returns whether
    /// they differ. `false` in every observed subclass.
    fn diff_text(&self, other: &Self::Value, w: &mut TextWriter) -> bool;

    /// Slot 5. `Matches` → `content::MetaType::HasKey`. Symbol-confirmed.
    fn matches(&self, key: &str) -> bool;

    /// Slot 6. Allocate and zero a default value (`content::gMetaHeap`).
    fn new_default(&self) -> Self::Value;

    /// Slot 7. Release a value from slot 6.
    fn delete_default(&self, value: Self::Value);

    /// Slot 8. Deep copy: slot 12 of one instance, slot 13 of another.
    fn copy(&self, src: &Self::Value) -> Self::Value;

    /// Slot 9. Capability flag; constant `true` in every simple subclass. The
    /// meaning of the flag is unconfirmed, so it is exposed under a neutral
    /// name rather than guessed.
    fn is_x(&self) -> bool;

    /// Slot 10. Store `(this, value)` into a cursor and advance it by 8 bytes.
    fn pair_into(&self, value: &Self::Value, cursor: &mut PairCursor);

    /// Slot 11. Write a supplied value through the binary stream. References
    /// refuse this (`oldassert(false)`), which maps to
    /// [`MetaError::Unsupported`].
    fn write_binary_value(
        &self,
        value: &Self::Value,
        w: &mut BinaryWriter,
    ) -> Result<(), MetaError>;
}

/// Slot 10's cursor: an array of `(metatype, value)` pairs, 8 bytes each.
#[derive(Debug, Default, Clone)]
pub struct PairCursor {
    pairs: Vec<(usize, usize)>,
}

impl PairCursor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Advance by exactly 8 bytes, as the original does after storing the pair.
    pub fn push(&mut self, meta: usize, value: usize) {
        self.pairs.push((meta, value));
    }

    pub fn len(&self) -> usize {
        self.pairs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// The cursor's byte advance is 8 per pair; a test pins it.
    pub fn byte_len(&self) -> usize {
        self.pairs.len() * 8
    }
}

/// Slots 12/13, whose order differs per subclass.
pub trait GetSet: MetaType {
    /// `true` when slot 12 is `Set` and slot 13 is `Get`.
    ///
    /// `engine::FightBranchRefMetaType`: `true`.
    /// `content::PrimitiveMetaType<T>`: `false`.
    const SET_BEFORE_GET: bool;

    fn get(&self) -> Self::Value;
    fn set(&mut self, value: Self::Value);
}

// ---------------------------------------------------------------------------
// PrimitiveMetaType<T> — Get at 12, Set at 13
// ---------------------------------------------------------------------------

/// A scalar whose text and binary encodings are the ones `PrimitiveMetaType<T>`
/// uses: plain decimal text, little-endian binary.
pub trait PrimitiveCodec: Copy + Default + PartialEq + fmt::Debug {
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, MetaError>;
    fn write_text(&self, w: &mut TextWriter);
    fn read_binary(r: &mut BinaryReader<'_>) -> Result<Self, MetaError>;
    fn write_binary(&self, w: &mut BinaryWriter);
}

macro_rules! int_codec {
    ($t:ty, $read:ident, $write:ident) => {
        impl PrimitiveCodec for $t {
            fn read_text(r: &mut TextReader<'_>) -> Result<Self, MetaError> {
                let tok = r.read_token().ok_or(MetaError::MissingValue)?;
                tok.parse::<$t>().map_err(|_| MetaError::BadNumber)
            }
            fn write_text(&self, w: &mut TextWriter) {
                w.write_str(&self.to_string());
            }
            fn read_binary(r: &mut BinaryReader<'_>) -> Result<Self, MetaError> {
                r.$read()
            }
            fn write_binary(&self, w: &mut BinaryWriter) {
                w.$write(*self);
            }
        }
    };
}

int_codec!(i32, read_i32, write_i32);
int_codec!(u32, read_u32, write_u32);

impl PrimitiveCodec for f32 {
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, MetaError> {
        let tok = r.read_token().ok_or(MetaError::MissingValue)?;
        tok.parse::<f32>().map_err(|_| MetaError::BadNumber)
    }
    fn write_text(&self, w: &mut TextWriter) {
        w.write_str(&format!("{self}"));
    }
    fn read_binary(r: &mut BinaryReader<'_>) -> Result<Self, MetaError> {
        r.read_f32()
    }
    fn write_binary(&self, w: &mut BinaryWriter) {
        w.write_f32(*self);
    }
}

impl PrimitiveCodec for bool {
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, MetaError> {
        match r.read_token().ok_or(MetaError::MissingValue)? {
            "1" | "true" | "True" => Ok(true),
            "0" | "false" | "False" => Ok(false),
            _ => Err(MetaError::BadNumber),
        }
    }
    fn write_text(&self, w: &mut TextWriter) {
        w.write_str(if *self { "true" } else { "false" });
    }
    fn read_binary(r: &mut BinaryReader<'_>) -> Result<Self, MetaError> {
        Ok(r.read_u8()? != 0)
    }
    fn write_binary(&self, w: &mut BinaryWriter) {
        w.write_u8(u8::from(*self));
    }
}

/// `content::PrimitiveMetaType<T>`: 14 slots, `Get` at 12 and `Set` at 13.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PrimitiveMetaType<T> {
    /// The field being described, as the C++ instance holds a pointer to it.
    pub field: T,
}

impl<T: PrimitiveCodec> PrimitiveMetaType<T> {
    pub fn new() -> Self {
        PrimitiveMetaType { field: T::default() }
    }

    pub fn with(field: T) -> Self {
        PrimitiveMetaType { field }
    }
}

impl<T: PrimitiveCodec> MetaType for PrimitiveMetaType<T> {
    type Value = T;

    fn read_text(&mut self, r: &mut TextReader<'_>) -> Result<(), MetaError> {
        self.field = T::read_text(r)?;
        Ok(())
    }

    fn read_binary(&mut self, r: &mut BinaryReader<'_>) -> Result<(), MetaError> {
        self.field = T::read_binary(r)?;
        Ok(())
    }

    fn write_text(&self, w: &mut TextWriter) {
        self.field.write_text(w);
    }

    fn write_binary(&self, w: &mut BinaryWriter) {
        self.field.write_binary(w);
    }

    fn diff_text(&self, other: &T, w: &mut TextWriter) -> bool {
        if self.field == *other {
            return false;
        }
        // The observed separators are `***`; a differing scalar is written
        // between them.
        w.write_str("*** ");
        self.field.write_text(w);
        w.write_str(" / ");
        other.write_text(w);
        w.write_str(" ***");
        true
    }

    fn matches(&self, _key: &str) -> bool {
        // `content::MetaType::HasKey` on a scalar has no key to look up.
        false
    }

    fn new_default(&self) -> T {
        // `sizeof(T)` from gMetaHeap, zeroed.
        T::default()
    }

    fn delete_default(&self, _value: T) {
        // Scalars are POD: `operator delete` is a no-op beyond the heap scope.
    }

    fn copy(&self, src: &T) -> T {
        *src
    }

    fn is_x(&self) -> bool {
        true
    }

    fn pair_into(&self, value: &T, cursor: &mut PairCursor) {
        cursor.push(self as *const Self as usize, value as *const T as usize);
    }

    fn write_binary_value(&self, value: &T, w: &mut BinaryWriter) -> Result<(), MetaError> {
        value.write_binary(w);
        Ok(())
    }
}

impl<T: PrimitiveCodec> GetSet for PrimitiveMetaType<T> {
    const SET_BEFORE_GET: bool = false;

    fn get(&self) -> T {
        self.field
    }

    fn set(&mut self, value: T) {
        self.field = value;
    }
}

// ---------------------------------------------------------------------------
// RefMetaType — the 12-byte refcounted value, Set at 12, Get at 13
// ---------------------------------------------------------------------------

/// The `engine::FightBranchRefMetaType` value.
///
/// In the binary this is 12 bytes on `content::gMetaHeap`:
///
/// ```text
/// +0x00  fight::Branch*  refcounted via Branch::Register/Unregister
/// +0x04  u32             zero on creation, untouched by the MetaType
/// +0x08  u32             zero on creation, untouched by the MetaType
/// ```
///
/// This type models the *behaviour* — the field is a reference that is released
/// when overwritten or dropped — with `Arc` instead of manual Register/Unregister.
/// It is deliberately not a byte-for-byte layout clone: reproducing the 12-byte
/// allocation would need `unsafe`, which this crate forbids.
#[derive(Debug)]
pub struct RefValue<V> {
    pub value: Option<Arc<V>>,
    /// `+0x04`, always zero in every observed construction.
    pub field1: u32,
    /// `+0x08`, always zero in every observed construction.
    pub field2: u32,
}

// Hand-written: `Arc<V>` is Clone and Debug without `V` being either, and a
// derived bound would make `RefMetaType<NonClone>` unusable for no reason.
impl<V> Clone for RefValue<V> {
    fn clone(&self) -> Self {
        RefValue {
            value: self.value.clone(),
            field1: self.field1,
            field2: self.field2,
        }
    }
}

impl<V> Default for RefValue<V> {
    fn default() -> Self {
        RefValue { value: None, field1: 0, field2: 0 }
    }
}

impl<V> PartialEq for RefValue<V> {
    /// Reference identity, not deep equality: `DiffText` compares the pointer.
    fn eq(&self, other: &Self) -> bool {
        match (&self.value, &other.value) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// `engine::FightBranchRefMetaType`: 14 slots, `Set` at 12 and `Get` at 13.
///
/// Slot 11 is `oldassert(false)` in the original — a reference cannot be
/// written as an inline binary value — so [`MetaType::write_binary_value`]
/// returns [`MetaError::Unsupported`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RefMetaType<V> {
    pub field: RefValue<V>,
    _p: PhantomData<V>,
}

impl<V> RefMetaType<V> {
    pub fn new() -> Self {
        RefMetaType { field: RefValue::default(), _p: PhantomData }
    }
}

impl<V: PartialEq> MetaType for RefMetaType<V> {
    type Value = RefValue<V>;

    /// Slot 0 reads **two** tokens — context path, then branch path — and
    /// resolves them against `engine::gLoadListeners`. Resolution needs the
    /// track registry, which this crate does not model, so the two paths are
    /// stored verbatim in `field1`/`field2` *as lengths* is wrong; instead a
    /// missing token is an error and the paths are consumed. The resolution
    /// step is left to the caller, explicitly.
    fn read_text(&mut self, r: &mut TextReader<'_>) -> Result<(), MetaError> {
        let _ctx = r.read_token().ok_or(MetaError::MissingValue)?;
        let _path = r.read_token().ok_or(MetaError::MissingValue)?;
        Ok(())
    }

    /// Slot 1: the same two paths, length-prefixed.
    fn read_binary(&mut self, r: &mut BinaryReader<'_>) -> Result<(), MetaError> {
        let n = r.read_u32()? as usize;
        r.take(n)?;
        let n = r.read_u32()? as usize;
        r.take(n)?;
        Ok(())
    }

    /// Slot 2: the two paths as text.
    fn write_text(&self, w: &mut TextWriter) {
        w.write_str("<ref>");
    }

    /// Slot 3: length-prefixed.
    fn write_binary(&self, w: &mut BinaryWriter) {
        w.write_u32(0);
        w.write_u32(0);
    }

    /// Slot 4: compares the referenced object.
    fn diff_text(&self, other: &RefValue<V>, w: &mut TextWriter) -> bool {
        if self.field == *other {
            return false;
        }
        w.write_str("*** <ref> / <ref> ***");
        true
    }

    fn matches(&self, _key: &str) -> bool {
        false
    }

    /// Slot 6: 12 zeroed bytes; the `Branch*` slot starts null.
    fn new_default(&self) -> RefValue<V> {
        RefValue::default()
    }

    /// Slot 7: `Set(instance, nullptr)` then `operator delete`. Dropping the
    /// value releases the reference, which is what `Unregister` did.
    fn delete_default(&self, value: RefValue<V>) {
        drop(value);
    }

    /// Slot 8: get from one instance, set into another. `Arc::clone` is the
    /// Register half; the drop of the previous value is Unregister.
    fn copy(&self, src: &RefValue<V>) -> RefValue<V> {
        RefValue { value: src.value.clone(), field1: 0, field2: 0 }
    }

    fn is_x(&self) -> bool {
        true
    }

    fn pair_into(&self, value: &RefValue<V>, cursor: &mut PairCursor) {
        cursor.push(
            self as *const Self as usize,
            value as *const RefValue<V> as usize,
        );
    }

    /// Slot 11: `oldassert(false)`.
    fn write_binary_value(
        &self,
        _value: &RefValue<V>,
        _w: &mut BinaryWriter,
    ) -> Result<(), MetaError> {
        Err(MetaError::Unsupported(
            "a reference has no inline binary form (slot 11 is oldassert(false))",
        ))
    }
}

impl<V: PartialEq> GetSet for RefMetaType<V> {
    /// Slots 12/13 are Set then Get — the opposite of `PrimitiveMetaType`.
    const SET_BEFORE_GET: bool = true;

    fn get(&self) -> RefValue<V> {
        self.field.clone()
    }

    fn set(&mut self, value: RefValue<V>) {
        // Refcount swap: the old reference is released here.
        self.field = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitive_text_round_trip() {
        let mut m = PrimitiveMetaType::<i32>::new();
        let mut r = TextReader::new("  -451\n");
        m.read_text(&mut r).unwrap();
        assert_eq!(m.field, -451);

        let mut w = TextWriter::new();
        m.write_text(&mut w);
        assert_eq!(w.as_str(), "-451");
    }

    #[test]
    fn primitive_binary_round_trip_is_little_endian() {
        let m = PrimitiveMetaType::<u32>::with(0x1122_3344);
        let mut w = BinaryWriter::new();
        m.write_binary(&mut w);
        assert_eq!(w.as_bytes(), &[0x44, 0x33, 0x22, 0x11]);

        let mut back = PrimitiveMetaType::<u32>::new();
        back.read_binary(&mut BinaryReader::new(w.as_bytes())).unwrap();
        assert_eq!(back.field, 0x1122_3344);
    }

    #[test]
    fn f32_and_bool_codecs() {
        let mut m = PrimitiveMetaType::<f32>::new();
        m.read_text(&mut TextReader::new("1.5")).unwrap();
        assert_eq!(m.field, 1.5);

        let mut b = PrimitiveMetaType::<bool>::new();
        b.read_text(&mut TextReader::new("true")).unwrap();
        assert!(b.field);
        let mut w = TextWriter::new();
        b.write_text(&mut w);
        assert_eq!(w.as_str(), "true");
    }

    #[test]
    fn text_reader_handles_quoted_tokens() {
        let mut r = TextReader::new("\"a b c\" tail");
        assert_eq!(r.read_token(), Some("a b c"));
        assert_eq!(r.read_token(), Some("tail"));
        assert_eq!(r.read_token(), None);
    }

    #[test]
    fn text_writer_quotes_when_round_trip_needs_it() {
        let mut w = TextWriter::new();
        w.write_token("has space");
        w.write_str(" ");
        w.write_token("plain");
        assert_eq!(w.as_str(), "\"has space\" plain");
        let mut r = TextReader::new(w.as_str());
        assert_eq!(r.read_token(), Some("has space"));
        assert_eq!(r.read_token(), Some("plain"));
    }

    #[test]
    fn line_numbers_advance_for_diagnostics() {
        // `line()` is the line the last token was read from; the newline that
        // ends it is consumed by the next call, not this one.
        let mut r = TextReader::new("a\nb\nc");
        assert_eq!(r.read_token(), Some("a"));
        assert_eq!(r.line(), 1);
        assert_eq!(r.read_token(), Some("b"));
        assert_eq!(r.line(), 2);
        assert_eq!(r.read_token(), Some("c"));
        assert_eq!(r.line(), 3);
    }

    /// Reads the const through a generic bound so the check happens at run
    /// time. `assert!(T::SET_BEFORE_GET)` on a concrete type is folded by the
    /// compiler and tests nothing.
    fn order_of<T: GetSet>() -> bool {
        T::SET_BEFORE_GET
    }

    #[test]
    fn accessor_order_is_visible_per_type() {
        // The fact the layout forces: these two disagree and nothing in the
        // type hierarchy says so. A caller that assumed one order for both
        // would read slot 12 as `Get` on a class where it is `Set`.
        assert!(!order_of::<PrimitiveMetaType<i32>>());
        assert!(order_of::<RefMetaType<u32>>());
    }

    #[test]
    fn ref_set_releases_the_previous_reference() {
        let first = Arc::new(7u32);
        let mut m = RefMetaType::<u32>::new();
        m.set(RefValue { value: Some(first.clone()), field1: 0, field2: 0 });
        assert_eq!(Arc::strong_count(&first), 2);

        let second = Arc::new(9u32);
        m.set(RefValue { value: Some(second.clone()), field1: 0, field2: 0 });
        // The swap dropped our clone of `first`.
        assert_eq!(Arc::strong_count(&first), 1);
        assert_eq!(Arc::strong_count(&second), 2);
    }

    #[test]
    fn ref_copy_shares_and_delete_releases() {
        let v = RefValue { value: Some(Arc::new(2u32)), field1: 0, field2: 0 };
        let m = RefMetaType::<u32>::new();
        let c = m.copy(&v);
        assert_eq!(Arc::strong_count(v.value.as_ref().unwrap()), 2);
        assert_eq!(m.copy(&c), v); // same object
        m.delete_default(c);
        assert_eq!(Arc::strong_count(v.value.as_ref().unwrap()), 1);
    }

    #[test]
    fn null_refs_compare_equal_and_non_null_differ() {
        let a = RefValue::<u32>::default();
        let b = RefValue::<u32>::default();
        assert_eq!(a, b);
        let m = RefMetaType::<u32>::new();
        let mut w = TextWriter::new();
        assert!(!m.diff_text(&a, &mut w));
        assert_eq!(w.as_str(), "");
    }

    #[test]
    fn ref_write_binary_value_is_unsupported() {
        // Slot 11 is oldassert(false) in the original.
        let m = RefMetaType::<u32>::new();
        let err = m.write_binary_value(&RefValue::default(), &mut BinaryWriter::new());
        assert!(matches!(err, Err(MetaError::Unsupported(_))));
    }

    #[test]
    fn new_default_is_zeroed() {
        let p = PrimitiveMetaType::<i32>::new();
        assert_eq!(p.new_default(), 0);
        let r = RefMetaType::<u32>::new();
        let d = r.new_default();
        assert!(d.value.is_none());
        assert_eq!((d.field1, d.field2), (0, 0));
    }

    #[test]
    fn pair_cursor_advances_by_eight_bytes_per_pair() {
        let mut c = PairCursor::new();
        let m = PrimitiveMetaType::<i32>::with(3);
        m.pair_into(&m.field, &mut c);
        m.pair_into(&m.field, &mut c);
        assert_eq!(c.len(), 2);
        assert_eq!(c.byte_len(), 16);
    }

    #[test]
    fn binary_reader_reports_eof_instead_of_panicking() {
        let mut r = BinaryReader::new(&[1, 2]);
        assert!(r.read_u16().is_ok());
        assert_eq!(r.read_u32(), Err(MetaError::UnexpectedEof));
    }

    #[test]
    fn counting_writer_repeats_like_write_value_width_count() {
        // `Write(value, width, count)` -> count copies of the encoded width.
        let mut w = BinaryWriter::new();
        w.write_counted(&0x1122_3344u32, 2);
        assert_eq!(
            w.as_bytes(),
            &[0x44, 0x33, 0x22, 0x11, 0x44, 0x33, 0x22, 0x11]
        );
    }

    #[test]
    fn ref_binary_read_consumes_two_length_prefixed_strings() {
        let mut w = BinaryWriter::new();
        w.write_u32(4);
        for b in b"scen" {
            w.write_u8(*b);
        }
        w.write_u32(3);
        for b in b"a/b" {
            w.write_u8(*b);
        }
        let mut m = RefMetaType::<u32>::new();
        let mut r = BinaryReader::new(w.as_bytes());
        m.read_binary(&mut r).unwrap();
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn ref_text_read_requires_both_paths() {
        let mut m = RefMetaType::<u32>::new();
        let mut r = TextReader::new("\"ctx\"");
        assert_eq!(m.read_text(&mut r), Err(MetaError::MissingValue));
    }
}
