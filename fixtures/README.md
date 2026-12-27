# Deployment acceptance test

Use synthetic data only. Run two complementary tests.

1. **Fixture replay.** Copy store/ into a temporary XDG_DATA_HOME/ravel and config.toml into XDG_CONFIG_HOME/ravel/config.toml. Create HOME/dev/atlas/src. Resolve that nested checkout. Supply December 29, 2026 to the briefing function and expect no items. For December 30 compare parsed output with context.json. On December 31 the same item must still be present. Run done twice and expect no items afterward.
2. **Round trip.** Start with a separate empty temporary home. Run init atlas in the checkout. Submit the SPEC capture example twice. Verify one file, one generated ID and created_new true then false. Start another process and use show to recover the reason for retaining blue. Test the date boundary using an injected clock or an isolated test harness. Run context from a different project and assert no Atlas data appears. Change the title under the same key and expect an error without overwriting the saved record.

The fixture ID is fixed for reproducibility. Compare generated IDs by consistency across commands, never by equality with this example.
