# Optional Linux toolchain. No Docker daemon or privileged device access is required by the normal builder.
FROM ubuntu:24.04
ARG DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
    python3 ca-certificates curl dpkg xz-utils fdisk kmod e2fsprogs tar \
    qemu-system-arm qemu-utils dosfstools && rm -rf /var/lib/apt/lists/*
ENV PYTHONDONTWRITEBYTECODE=1
WORKDIR /src
COPY builder/ /src/builder/
COPY payload/ /src/payload/
COPY install/ /src/install/
COPY fixtures/ /src/fixtures/
ENTRYPOINT ["python3","-B","-u","/src/builder/build.py"]
