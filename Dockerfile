FROM scratch
ARG TARGETARCH
LABEL org.opencontainers.image.source="https://github.com/nazozero/nazo-state"
COPY LICENSE THIRD_PARTY_NOTICES-${TARGETARCH}.txt /
COPY --chmod=755 server-${TARGETARCH} /nazo-state-server
USER 65532:65532
WORKDIR /data
EXPOSE 6379
ENTRYPOINT ["/nazo-state-server"]
CMD ["127.0.0.1:6379", "128"]
