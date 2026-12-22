package dev.loma.probe;

import dev.loma.probe.IProbeCallback;

interface IProbeService {
    void destroy() = 16777114; // รหัสที่ Shizuku กำหนด
    int uid() = 1;
    Bundle read(String expected) = 2;
    void write(String text) = 3;
    void watch(IProbeCallback callback) = 4;
    void unwatch() = 5;
}
