//! Detection of ONNX networks that keep tensor data outside their own file.

const TENSOR_DATA_LOCATION: u64 = 14;
const LOCATION_EXTERNAL: u64 = 1;
const START_GROUP: u64 = 3;
const END_GROUP: u64 = 4;

/// Whether a tensor anywhere in `network`, a serialized ONNX `ModelProto`, says that its data lies
/// outside the file.
///
/// Reading a damaged message stops at the damage, so a damaged network can give `false`.
pub(crate) fn has_external_data(network: &[u8]) -> bool {
    let mut pending = vec![(Message::Model, network)];
    while let Some((message, bytes)) = pending.pop() {
        for (number, value) in Fields(bytes) {
            match value {
                Value::Varint(location) if message.is_external(number, location) => return true,
                Value::Bytes(bytes) => {
                    pending.extend(message.child(number).map(|child| (child, bytes)));
                }
                _ => {}
            }
        }
    }
    false
}

/// The messages of `onnx.proto` through which a tensor can be reached.
#[derive(Clone, Copy)]
enum Message {
    Model,
    Training,
    Graph,
    Node,
    Function,
    Attribute,
    SparseTensor,
    Tensor,
}

impl Message {
    fn child(self, field: u64) -> Option<Self> {
        match (self, field) {
            (Self::Model, 20) => Some(Self::Training),
            (Self::Model, 25) => Some(Self::Function),
            (Self::Model, 7) | (Self::Training, 1 | 2) | (Self::Attribute, 6 | 11) => {
                Some(Self::Graph)
            }
            (Self::Graph, 1) | (Self::Function, 7) => Some(Self::Node),
            (Self::Node, 5) | (Self::Function, 11) => Some(Self::Attribute),
            (Self::Graph, 15) | (Self::Attribute, 22 | 23) => Some(Self::SparseTensor),
            (Self::Graph, 5) | (Self::Attribute, 5 | 10) | (Self::SparseTensor, 1 | 2) => {
                Some(Self::Tensor)
            }
            _ => None,
        }
    }

    fn is_external(self, field: u64, value: u64) -> bool {
        // Protobuf keeps the low 32 bits of an enum value.
        matches!(self, Self::Tensor)
            && field == TENSOR_DATA_LOCATION
            && value & u64::from(u32::MAX) == LOCATION_EXTERNAL
    }
}

enum Value<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Other,
}

/// The fields of one serialized protobuf message, up to the first malformed one.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn varint(&mut self) -> Option<u64> {
        let mut value = 0;
        for shift in (0..u64::BITS).step_by(7) {
            let (byte, rest) = self.0.split_first()?;
            self.0 = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        Some(taken)
    }

    fn tag(&mut self) -> Option<(u64, u64)> {
        // Protobuf readers drop the bits of a tag above the low 32.
        let tag = self.varint()? & u64::from(u32::MAX);
        let number = tag >> 3;
        (number != 0).then_some((number, tag & 0b111))
    }

    /// Skips the rest of a group, and every group inside it.
    fn skip_group(&mut self) -> Option<()> {
        let mut open_groups = 1_usize;
        while open_groups > 0 {
            match self.tag()?.1 {
                START_GROUP => open_groups += 1,
                END_GROUP => open_groups -= 1,
                wire_type => {
                    self.value(wire_type)?;
                }
            }
        }
        Some(())
    }

    fn value(&mut self, wire_type: u64) -> Option<Value<'a>> {
        match wire_type {
            0 => self.varint().map(Value::Varint),
            1 => self.take(8).map(|_| Value::Other),
            2 => {
                let len = usize::try_from(self.varint()?).ok()?;
                self.take(len).map(Value::Bytes)
            }
            START_GROUP => self.skip_group().map(|()| Value::Other),
            5 => self.take(4).map(|_| Value::Other),
            _ => None,
        }
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = (u64, Value<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        let (number, wire_type) = self.tag()?;
        self.value(wire_type).map(|value| (number, value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXTERNAL: [u8; 2] = [14 << 3, 1];
    const EMBEDDED: [u8; 2] = [14 << 3, 0];

    const PATHS_TO_A_TENSOR: [&[u64]; 13] = [
        &[7, 5],
        &[7, 15, 1],
        &[7, 15, 2],
        &[7, 1, 5, 5],
        &[7, 1, 5, 10],
        &[7, 1, 5, 6, 5],
        &[7, 1, 5, 11, 5],
        &[7, 1, 5, 22, 1],
        &[7, 1, 5, 23, 1],
        &[25, 7, 5, 5],
        &[25, 11, 5],
        &[20, 1, 5],
        &[20, 2, 5],
    ];

    fn varint(mut value: u64) -> Vec<u8> {
        let mut bytes = Vec::new();
        while value > 0x7f {
            bytes.push((value & 0x7f) as u8 | 0x80);
            value >>= 7;
        }
        bytes.push(value as u8);
        bytes
    }

    fn field(number: u64, content: &[u8]) -> Vec<u8> {
        [
            varint(number << 3 | 2),
            varint(content.len() as u64),
            content.to_vec(),
        ]
        .concat()
    }

    fn nested(path: &[u64], content: &[u8]) -> Vec<u8> {
        path.iter()
            .rev()
            .fold(content.to_vec(), |inner, number| field(*number, &inner))
    }

    #[test]
    fn an_external_tensor_is_found_wherever_onnx_allows_a_tensor() {
        for path in PATHS_TO_A_TENSOR {
            assert!(has_external_data(&nested(path, &EXTERNAL)), "{path:?}");
            assert!(!has_external_data(&nested(path, &EMBEDDED)), "{path:?}");
        }
    }

    #[test]
    fn fields_before_the_location_are_skipped() {
        let fixed32 = [&[9 << 3 | 5][..], &[1; 4]].concat();
        let fixed64 = [&[10 << 3 | 1][..], &[1; 8]].concat();
        let name = field(8, &[b'n'; 300]);
        let group = [15 << 3 | 3, 15 << 3 | 4];
        let tensor = [
            &fixed32[..],
            &fixed64,
            &name,
            &group,
            &[2 << 3, 1],
            &EXTERNAL,
        ]
        .concat();
        assert!(has_external_data(&nested(&[7, 5], &tensor)));
    }

    #[test]
    fn a_location_inside_an_unknown_group_does_not_count() {
        let group = |content: &[u8]| [&[15 << 3 | 3], content, &[15 << 3 | 4]].concat();
        for unknown in [
            group(&EXTERNAL),
            group(&[group(&[]), EXTERNAL.to_vec()].concat()),
        ] {
            let embedded = [&unknown[..], &EMBEDDED].concat();
            assert!(
                !has_external_data(&nested(&[7, 5], &embedded)),
                "{unknown:?}"
            );
            let external = [&unknown[..], &EXTERNAL].concat();
            assert!(
                has_external_data(&nested(&[7, 5], &external)),
                "{unknown:?}"
            );
        }
    }

    #[test]
    fn reading_stops_at_a_group_that_does_not_open_or_close() {
        for damage in [15 << 3 | 3, 15 << 3 | 4] {
            let tensor = [&[damage][..], &EXTERNAL].concat();
            assert!(!has_external_data(&nested(&[7, 5], &tensor)), "{damage}");
        }
    }

    #[test]
    fn only_the_low_32_bits_of_a_location_count() {
        let tensor = [varint(14 << 3), varint(1 << 32 | 1)].concat();
        assert!(has_external_data(&nested(&[7, 5], &tensor)));
    }

    #[test]
    fn only_the_low_32_bits_of_a_tag_count() {
        let graph = field(5, &EXTERNAL);
        let network = [
            varint(1 << 32 | 7 << 3 | 2),
            varint(graph.len() as u64),
            graph,
        ]
        .concat();
        assert!(has_external_data(&network));
    }

    #[test]
    fn a_later_tensor_is_found_after_an_embedded_one() {
        let graph = [field(5, &EMBEDDED), field(5, &EXTERNAL)].concat();
        assert!(has_external_data(&field(7, &graph)));
    }

    #[test]
    fn the_same_field_outside_a_tensor_is_no_location() {
        for path in [&[][..], &[7], &[7, 1], &[7, 1, 5], &[7, 15]] {
            assert!(!has_external_data(&nested(path, &EXTERNAL)), "{path:?}");
        }
    }

    #[test]
    fn damaged_bytes_are_not_external() {
        let whole = nested(&[7, 5], &EXTERNAL);
        for len in 0..whole.len() {
            assert!(!has_external_data(&whole[..len]), "{len}");
        }
        for damaged in [&[0xff; 32][..], b"not a network", &[0, 1], &[7 << 3 | 7]] {
            assert!(!has_external_data(damaged), "{damaged:?}");
        }
    }

    #[test]
    fn deep_nesting_needs_no_deep_stack() {
        let path = [&[7][..], &[1, 5, 6].repeat(2_000), &[5]].concat();
        assert!(has_external_data(&nested(&path, &EXTERNAL)));
    }
}
