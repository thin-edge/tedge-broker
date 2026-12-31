# Runs tests/bench against tedge-broker, nats-server and mosquitto on
# Linux (musl), so the figures are reproducible and comparable across
# machines. Build it with tests/bench/docker.sh, which cross-compiles
# the broker for each platform first:
#
#   tests/bench/docker.sh                       # this machine's platform
#   PLATFORMS="linux/arm64 linux/amd64" tests/bench/docker.sh
#
# The build context is tests/bench, holding the broker for each
# platform at bin/tedge-broker-<TARGETARCH> (amd64, arm64).

ARG GO_VERSION=1.26
ARG ALPINE_VERSION=3.22
# From tests/nats-server-version, by docker.sh
ARG NATS_SERVER_VERSION

FROM golang:${GO_VERSION}-alpine${ALPINE_VERSION} AS go
ARG NATS_SERVER_VERSION
ENV CGO_ENABLED=0
WORKDIR /src
COPY go.mod go.sum ./
RUN go mod download
COPY *.go ./
COPY cmd ./cmd
COPY mqttraw ./mqttraw
RUN go build -trimpath -o /out/brokerbench . && go build -trimpath -o /out/powercut ./cmd/powercut
# The reference broker, built from its tagged module (checked against the Go checksum database)
RUN GOBIN=/out go install -trimpath -ldflags "-s -w" github.com/nats-io/nats-server/v2@${NATS_SERVER_VERSION}

FROM alpine:${ALPINE_VERSION}
ARG TARGETARCH
RUN apk add --no-cache bash mosquitto
COPY --from=go /out/ /usr/local/bin/
COPY bin/tedge-broker-${TARGETARCH} /usr/local/bin/tedge-broker
COPY run.sh /bench/run.sh
WORKDIR /bench
ENV TEDGE_BROKER=/usr/local/bin/tedge-broker \
    NATS_SERVER=/usr/local/bin/nats-server \
    MOSQUITTO=/usr/sbin/mosquitto \
    BROKERBENCH=/usr/local/bin/brokerbench
ENTRYPOINT ["/bench/run.sh", "/results"]
