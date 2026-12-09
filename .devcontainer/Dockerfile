# Build environment for Servo + Equis on Ubuntu 24.04.
# Package list follows Servo's own Linux bootstrap (python/servo/platform/linux.py).
FROM mcr.microsoft.com/devcontainers/base:ubuntu-24.04

RUN apt-get update && export DEBIAN_FRONTEND=noninteractive && apt-get install -y --no-install-recommends \
      build-essential clang lld llvm-dev libclang-dev cmake ninja-build m4 gperf pkg-config \
      python3 python3-pip python3-venv curl git ccache \
      libssl-dev libdbus-1-dev libudev-dev libunwind-dev liblzma-dev libglib2.0-dev \
      libfreetype6-dev libfontconfig1-dev libharfbuzz-dev fonts-dejavu fonts-noto-core \
      libx11-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxmu-dev xorg-dev \
      libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev \
      libegl1-mesa-dev libgles2-mesa-dev libgl1-mesa-dri libvulkan1 mesa-vulkan-drivers \
      libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev libgstreamer-plugins-bad1.0-dev \
      gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav \
    && rm -rf /var/lib/apt/lists/*
