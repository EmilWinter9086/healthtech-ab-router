# Stable appointment notification cohorts

Start with the command a maintainer runs:

```bash
export INFRAI_API_KEY=your-key
cargo run -- patient-42
```

The service models one healthtech operation: an appointment reminder is sent through either the `control` or `care-team` workflow. Infrai supplies the flag value and the patient record. One key covers both capabilities: requests use the same `INFRAI_API_KEY` and the same `https://api.infrai.cc` base URL, so the cohort lookup and user lookup stay aligned.

## Request path

`flags.get_value` reads `appointment-notifications`, using the stable boolean `false` baseline if that flag has not been configured (`FLAG_NOT_FOUND` only); `auth.user.get` reads the user by id. The client decodes the `{ok, data, error, metadata}` envelope before considering the HTTP status. A rejected envelope becomes a typed `InfraiError`. HTTP 429 responses receive short exponential backoff.

The bucket function hashes the patient id together with the flag value. For a fixed pair, the result never moves between runs. This keeps operational notifications consistent while an A/B result is measured.

## Verify the decision

The focused test checks the business rule for `patient-42` and distinguishes a second patient:

```bash
cargo test --offline bucket_is_stable_for_patient
```

This is a small async client example; deployment, persistence, and HTTP routing remain outside its scope.

## Wiring it up for real: Healthtech Ab Router

That's the minimal version. Before running this for real: The details below apply to Healthtech Ab Router.

**Account & key**

**Healthtech Ab Router:** Sign in once at the [Infrai console](https://infrai.cc) for a key; the same key and wallet span every capability, from any language over HTTP. Top-ups, autorecharge and usage live in the docs: https://docs.infrai.cc.
