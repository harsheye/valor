The two tiny synthetic Matroska files use the MIT-licensed Caramel test generator at 051d7f489224dc0c024af040f7f7d611a6c0e798, crates/caramel-streamer/tests/dolby_vision_direct_play.rs. See packaging/licenses/Caramel-MIT.txt. They contain fabricated NAL payloads for byte-level testing, not a decodable film. To regenerate, add this test to that module and run it from the upstream checkout.

```rust
#[test]
fn export_valor_fixture() {
    let built = build_file();
    let expected = read_all(&built.bytes, &plan_for(&built.bytes));
    assert_frames_converted(&built, &expected);
    std::fs::write("valor-p7.mkv", built.bytes).unwrap();
    std::fs::write("valor-81.mkv", expected).unwrap();
}
```
