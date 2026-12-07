//! Property tests: COBS and frame round trips, deframer robustness (differential against a simple
//! model of the reference deframer), canonical CBOR idempotence, and "decoders never panic".

use m80_proto::chan::control::{Hello, HelloRsp, Info, TimeSet};
use m80_proto::chan::files::{ListRsp, WriteBegin, WriteChunk};
use m80_proto::chan::plugins;
use m80_proto::chan::system::{Stats, Subscribe};
use m80_proto::msg::{Bytes, ErrPayload, Message};
use m80_proto::{cobs, crc, Deframer, Frame, Kind, Value, MAX_FRAME, MIN_FRAME};
use proptest::prelude::*;

fn kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        Just(Kind::Req),
        Just(Kind::Rsp),
        Just(Kind::Evt),
        Just(Kind::Err)
    ]
}

fn frame(max_payload: usize) -> impl Strategy<Value = Frame> {
    (
        any::<u8>(),
        kind(),
        any::<u16>(),
        any::<u16>(),
        prop::collection::vec(any::<u8>(), 0..max_payload),
    )
        .prop_map(|(c, k, s, m, p)| Frame::new(c, k, s, m, p))
}

/// Straightforward model of `Deframer` in tools/m80link.py (plus discard-until-delimiter on
/// overflow): split on 0x00, COBS-decode, check length, CRC, version and kind.
fn model_deframe(stream: &[u8]) -> Vec<Frame> {
    let max_encoded = MAX_FRAME + MAX_FRAME / 254 + 2;
    let mut out = vec![];
    let mut blocks: Vec<&[u8]> = stream.split(|&b| b == 0).collect();
    blocks.pop(); // bytes after the last delimiter are an incomplete frame
    for block in blocks {
        if block.is_empty() || block.len() > max_encoded {
            continue;
        }
        let Ok(d) = cobs::decode(block) else { continue };
        if d.len() < MIN_FRAME || d.len() > MAX_FRAME {
            continue;
        }
        let (body, c) = d.split_at(d.len() - 2);
        if crc::crc16(body) != u16::from_le_bytes([c[0], c[1]]) || body[0] != 1 {
            continue;
        }
        let Some(k) = Kind::from_u8(body[2]) else {
            continue;
        };
        out.push(Frame::new(
            body[1],
            k,
            u16::from_le_bytes([body[3], body[4]]),
            u16::from_le_bytes([body[5], body[6]]),
            body[7..].to_vec(),
        ));
    }
    out
}

fn feed_chunked(stream: &[u8], cuts: &[usize]) -> Vec<Frame> {
    let mut d = Deframer::default();
    let mut out = vec![];
    let mut start = 0;
    let mut sorted: Vec<usize> = cuts.iter().map(|c| c % (stream.len() + 1)).collect();
    sorted.sort_unstable();
    for c in sorted {
        if c > start {
            out.extend(d.feed(&stream[start..c]));
            start = c;
        }
    }
    out.extend(d.feed(&stream[start..]));
    out
}

/// Arbitrary CBOR values (no NaN, since NaN != NaN).
fn value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        (m80_proto::cbor::INT_MIN..=m80_proto::cbor::INT_MAX).prop_map(Value::Integer),
        any::<u64>().prop_map(Value::from),
        any::<i32>().prop_map(Value::from),
        prop::collection::vec(any::<u8>(), 0..40).prop_map(Value::Bytes),
        ".{0,20}".prop_map(Value::Text),
        any::<bool>().prop_map(Value::Bool),
        Just(Value::Null),
        Just(Value::Undefined),
        any::<f64>()
            .prop_filter("no NaN", |f| !f.is_nan())
            .prop_map(Value::Float),
        any::<f32>()
            .prop_filter("no NaN", |f| !f.is_nan())
            .prop_map(|f| Value::Float(f as f64)),
    ];
    leaf.prop_recursive(4, 64, 8, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..8).prop_map(Value::Array),
            prop::collection::vec((inner.clone(), inner.clone()), 0..6).prop_map(Value::Map),
            (0u64..1000, inner).prop_map(|(t, v)| Value::Tag(t, Box::new(v))),
        ]
    })
}

fn opt<T: std::fmt::Debug + Clone + 'static>(
    s: impl Strategy<Value = T> + 'static,
) -> BoxedStrategy<Option<T>> {
    prop::option::of(s).boxed()
}

fn stats() -> impl Strategy<Value = Stats> {
    (
        (
            opt(0u32..=1000),
            opt(prop::collection::vec(0u32..=1000, 0..64)),
            opt(any::<u32>()),
            opt(any::<i32>()),
            opt(0u32..=1000),
            opt(any::<i32>()),
            opt(any::<u32>()),
        ),
        (
            opt(any::<u32>()),
            opt(any::<u32>()),
            opt(any::<u32>()),
            opt(any::<u64>()),
            opt(any::<u64>()),
            opt(any::<u64>()),
        ),
    )
        .prop_map(
            |(
                (cpu, cpu_cores, cpu_mhz, cpu_temp, gpu, gpu_temp, gpu_mem_used),
                (gpu_mem_total, mem_used, mem_total, net_up, net_down, ts),
            )| Stats {
                cpu,
                cpu_cores,
                cpu_mhz,
                cpu_temp,
                gpu,
                gpu_temp,
                gpu_mem_used,
                gpu_mem_total,
                mem_used,
                mem_total,
                net_up,
                net_down,
                ts,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn cobs_round_trip(data in prop::collection::vec(any::<u8>(), 0..5000)) {
        let enc = cobs::encode(&data);
        prop_assert!(!enc.contains(&0));
        prop_assert!(enc.len() <= cobs::max_encoded_len(data.len()));
        prop_assert_eq!(cobs::decode(&enc).unwrap(), data);
    }

    #[test]
    fn cobs_decode_never_panics(data in prop::collection::vec(any::<u8>(), 0..600)) {
        let _ = cobs::decode(&data);
    }

    #[test]
    fn frame_round_trip(f in frame(MAX_FRAME - MIN_FRAME + 1)) {
        let w = f.encode().unwrap();
        prop_assert_eq!(*w.last().unwrap(), 0);
        prop_assert!(!w[..w.len() - 1].contains(&0));
        prop_assert_eq!(Frame::decode(&w[..w.len() - 1]).unwrap(), f);
    }

    #[test]
    fn deframer_recovers_valid_frames_between_garbage(
        frames in prop::collection::vec(frame(300), 1..8),
        garbage in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..100), 8),
        cuts in prop::collection::vec(any::<usize>(), 0..20),
    ) {
        // garbage, 00, frame, garbage, 00, frame, ...: a 0x00 always closes the garbage, so every
        // valid frame must come out, in order.
        let mut stream = vec![];
        for (i, f) in frames.iter().enumerate() {
            stream.extend(&garbage[i]);
            stream.push(0);
            stream.extend(f.encode().unwrap());
        }
        let got = feed_chunked(&stream, &cuts);
        let mut it = got.iter();
        for f in &frames {
            prop_assert!(it.any(|g| g == f), "frame {:?} missing", f);
        }
    }

    #[test]
    fn deframer_matches_model_on_arbitrary_streams(
        stream in prop::collection::vec(prop_oneof![3 => any::<u8>(), 1 => Just(0u8)], 0..3000),
        cuts in prop::collection::vec(any::<usize>(), 0..30),
    ) {
        prop_assert_eq!(feed_chunked(&stream, &cuts), model_deframe(&stream));
    }

    #[test]
    fn deframer_matches_model_on_corrupted_valid_streams(
        frames in prop::collection::vec(frame(200), 1..6),
        flips in prop::collection::vec((any::<usize>(), 1u8..=255), 1..4),
        cuts in prop::collection::vec(any::<usize>(), 0..20),
    ) {
        let mut stream: Vec<u8> = frames.iter().flat_map(|f| f.encode().unwrap()).collect();
        for (pos, x) in flips {
            let i = pos % stream.len();
            stream[i] ^= x;
        }
        let got = feed_chunked(&stream, &cuts);
        prop_assert_eq!(&got, &model_deframe(&stream));
        // Anything yielded carries a valid CRC by construction of the model; additionally it must
        // re-encode to a decodable frame.
        for f in got {
            let w = f.encode().unwrap();
            prop_assert!(Frame::decode(&w[..w.len() - 1]).is_ok());
        }
    }

    #[test]
    fn deframer_handles_oversized_blocks(
        len in (MAX_FRAME + 20)..(MAX_FRAME * 2),
        tail in frame(50),
    ) {
        let mut stream = vec![0x42u8; len];
        stream.push(0);
        stream.extend(tail.encode().unwrap());
        let mut d = Deframer::default();
        prop_assert_eq!(d.feed(&stream), vec![tail]);
    }

    #[test]
    fn cbor_canonical_is_idempotent_and_lossless(v in value()) {
        let enc = v.to_canonical();
        let dec = Value::decode_exact(&enc).unwrap();
        prop_assert_eq!(dec.to_canonical(), enc);
    }

    #[test]
    fn cbor_decode_never_panics(data in prop::collection::vec(any::<u8>(), 0..300)) {
        if let Ok(v) = Value::decode(&data) {
            let _ = v.to_canonical();
        }
    }

    #[test]
    fn stats_round_trip(s in stats()) {
        prop_assert_eq!(Stats::decode(&s.encode()).unwrap(), s);
    }

    #[test]
    fn write_chunk_round_trip(xfer in any::<u32>(), off in any::<u64>(), data in prop::collection::vec(any::<u8>(), 0..4000)) {
        let c = WriteChunk { xfer, off, data: Bytes(data) };
        prop_assert_eq!(WriteChunk::decode(&c.encode()).unwrap(), c);
    }

    #[test]
    fn typed_decoders_never_panic(data in prop::collection::vec(any::<u8>(), 0..200)) {
        let _ = Hello::decode(&data);
        let _ = HelloRsp::decode(&data);
        let _ = TimeSet::decode(&data);
        let _ = Info::decode(&data);
        let _ = Stats::decode(&data);
        let _ = Subscribe::decode(&data);
        let _ = WriteBegin::decode(&data);
        let _ = WriteChunk::decode(&data);
        let _ = ListRsp::decode(&data);
        let _ = plugins::ListRsp::decode(&data);
        let _ = ErrPayload::decode(&data);
    }
}
