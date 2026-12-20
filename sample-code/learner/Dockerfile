# Build from sample-code/ with:
#   docker build -f learner/Dockerfile -t achl-learner:local \
#     --build-context harness2=<path-to-harness2-clone> learner
# harness2 is installed from the named build context (no network git fetch), and only
# at the pinned commit.
FROM python:3.12-slim AS src
SHELL ["/bin/bash", "-o", "pipefail", "-c"]
RUN apt-get update \
 && apt-get install -y --no-install-recommends git \
 && rm -rf /var/lib/apt/lists/*
COPY --from=harness2 . /opt/harness2-ctx
# Install from a clean `git archive` of the pin, never the working tree: ignored files
# (build/, *.egg-info) in the context cannot reach the wheel. HEAD must equal the pin.
RUN cd /opt/harness2-ctx \
 && test "$(git -c safe.directory='*' rev-parse HEAD)" = "6868817518876de8fd170c6a8354daca273b6191" \
 || { echo "harness2 context HEAD is not 6868817518876de8fd170c6a8354daca273b6191" >&2; exit 1; }
RUN mkdir /opt/harness2 \
 && git -c safe.directory='*' -C /opt/harness2-ctx archive 6868817518876de8fd170c6a8354daca273b6191 | tar -x -C /opt/harness2

FROM python:3.12-slim
RUN groupadd -g 1001 learner && useradd -u 1001 -g 1001 -m learner
COPY --from=src /opt/harness2 /opt/harness2
RUN pip install --no-cache-dir /opt/harness2 pytest
WORKDIR /app
COPY achl_learner ./achl_learner
# test_qualify.py needs the repo's rust-lightweight-agent fixtures, so it runs on the host only.
COPY tests/fake_be.py tests/fixtures_study.py tests/test_adapter_proposer.py \
     tests/test_convert.py tests/test_h2_demo.py tests/test_preflight.py tests/test_worker.py \
     tests/test_study_arms.py tests/test_final_fixes.py ./tests/
# The learner's only writable state: compose mounts the learner-data volume here (it inherits this ownership).
RUN mkdir /data && chown 1001:1001 /data
# Build-time check: no forbidden agent runtime may be installed or on PATH.
RUN for b in opencode bun claude codex gcloud; do \
      if command -v "$b" >/dev/null 2>&1; then echo "forbidden runtime: $b" >&2; exit 1; fi; \
    done
USER 1001
ENTRYPOINT ["python", "-m", "achl_learner.worker"]
