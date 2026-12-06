#include <cstdlib>
#include <arpa/inet.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <unistd.h>
#include <algorithm>
#include <cassert>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <string>
#include <thread>
#include <vector>
using Stamp = unsigned long long;
static Stamp now() {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (Stamp)t.tv_sec * 1000000000 + t.tv_nsec;
}
static void pin(int cpu) {
    cpu_set_t set;
    CPU_ZERO(&set);
    CPU_SET(cpu, &set);
    assert(pthread_setaffinity_np(pthread_self(), sizeof(set), &set) == 0);
}
static void waitfor(Stamp t) { while (now() < t) { __builtin_ia32_pause(); } }
static std::string cmd(std::initializer_list<std::string> parts) {
    std::string s = "*" + std::to_string(parts.size()) + "\r\n";
    for (auto &p : parts) s += "$" + std::to_string(p.size()) + "\r\n" + p + "\r\n";
    return s;
}
static int openfd(int port) {
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    sockaddr_in addr{AF_INET, htons((uint16_t)port), {htonl(INADDR_LOOPBACK)}, {}};
    assert(fd >= 0 && connect(fd, (sockaddr *)&addr, sizeof(addr)) == 0);
    int on = 1;
    assert(setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &on, sizeof(on)) == 0);
    return fd;
}
static void sendall(int fd, const std::string &s) {
    for (size_t n = 0; n < s.size();) {
        ssize_t w = send(fd, s.data()+n, s.size()-n, MSG_NOSIGNAL);
        assert(w > 0);
        n += w;
    }
}
static void expect(int fd, const std::string &expected, std::string &buf) {
    buf.resize(expected.size());
    for (size_t n = 0; n < buf.size();) {
        ssize_t r = recv(fd, buf.data()+n, buf.size()-n, 0);
        assert(r > 0);
        n += r;
    }
    assert(buf == expected);
}
static void stats(const char *name, const std::vector<Stamp> &arrive,
                  const std::vector<Stamp> &leave) {
    std::vector<Stamp> d(arrive.size());
    for (size_t i = 0; i < d.size(); ++i) { assert(leave[i] >= arrive[i]); d[i]=leave[i]-arrive[i]; }
    std::sort(d.begin(), d.end());
    auto q = [&](int p){ return d[(d.size()*p + 999) / 1000 - 1]; };
    printf(",\"%s\":[%llu,%llu,%llu,%llu]",name,q(500),q(950),q(990),q(999));
}
int main(int argc, char **argv) {
    assert(argc == 6);
    const int port = atoi(argv[1]), n = atoi(argv[2]), period = atoi(argv[3]),
              slow_period = atoi(argv[4]), bytes = atoi(argv[5]);
    assert(n > 0 && period > 0 && slow_period >= 0 && bytes > 0);
    pin(2);
    const int fast = openfd(port);
    const std::string small(64, 'x');
    const auto get = cmd({"GET", "fast"});
    const auto answer = "$64\r\n" + small + "\r\n";
    std::string buf;
    sendall(fast, cmd({"SET", "fast", small})); expect(fast, "+OK\r\n", buf);
    for (int i = 0; i < 1000; ++i) { sendall(fast, get); expect(fast, answer, buf); }
    const int slow = slow_period ? openfd(port) : -1;
    const int cycles = slow_period ? (Stamp)n * period / slow_period : 0;
    const std::string a(bytes, 'a'), b(bytes, 'b');
    const std::string header = "$" + std::to_string(bytes) + "\r\n";
    const std::string payloads[] = {cmd({"SET", "large", a, "NX"}), cmd({"SET", "large", b, "NX"})};
    const std::string replies[] = {header + a + "\r\n", header + b + "\r\n"};
    const auto read = cmd({"GET", "large"}), del = cmd({"DEL", "large"});
    const Stamp start = now() + 50000000;
    std::vector<Stamp> ft(n), fs(n), fr(n), st(cycles), ss(cycles), sr(cycles);
    std::thread sender([&] {
        pin(1);
        for (int i = 0; i < n; ++i) {
            ft[i] = start + (Stamp)i * period;
            waitfor(ft[i]); fs[i] = now(); sendall(fast, get);
        }
    });
    std::thread bulk([&] {
        pin(3);
        std::string buf;
        for (int i = 0; i < cycles; ++i) {
            st[i] = start + (Stamp)i * slow_period;
            waitfor(st[i]); ss[i] = now();
            sendall(slow, payloads[i % 2]); expect(slow, "+OK\r\n", buf);
            sendall(slow, read); expect(slow, replies[i % 2], buf);
            sendall(slow, del); expect(slow, ":1\r\n", buf);
            sr[i] = now();
        }
        if (slow >= 0) {
            sendall(slow, read); expect(slow, "$-1\r\n", buf);
        }
    });
    for (int i = 0; i < n; ++i) { expect(fast, answer, buf); fr[i] = now(); }
    sender.join(); bulk.join();
    close(fast);
    if (const char *trace=std::getenv("NSTATE_CLIENT_TRACE")) {
        FILE *out=std::fopen(trace,"wb");
        assert(out);
        static_assert(sizeof(Stamp)==8);
        for (int i=0;i<n;++i) {
            Stamp row[]={ft[i],fs[i],fr[i]};
            assert(std::fwrite(row,sizeof(Stamp),3,out)==3);
        }
        assert(std::fclose(out)==0);
    }

    printf("{\"small\":%d,\"cycles\":%d,\"small_ns\":%llu,\"elapsed_ns\":%llu",
        n, cycles, fr.back() - start, std::max(fr.back(), cycles ? sr.back() : start) - start);
    stats("scheduled", ft, fr);
    stats("send", fs, fr);
    stats("presend", ft, fs);
    if (cycles) { stats("bulk_scheduled", st, sr); stats("bulk_send", ss, sr); }
    printf("}\n");
}
