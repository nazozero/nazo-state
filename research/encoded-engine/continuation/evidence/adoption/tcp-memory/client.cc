#include <algorithm>
#include <arpa/inet.h>
#include <array>
#include <barrier>
#include <cassert>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <netinet/tcp.h>
#include <string>
#include <thread>
#include <unistd.h>
#include <vector>

using Clock = std::chrono::steady_clock;
using NS = std::chrono::nanoseconds;
using std::string;
using std::vector;

static string command(std::initializer_list<string> parts) {
    string out = "*" + std::to_string(parts.size()) + "\r\n";
    for (const auto &part : parts) out += "$" + std::to_string(part.size()) + "\r\n" + part + "\r\n";
    return out;
}
static int connect_to(int port) {
    int fd = socket(AF_INET, SOCK_STREAM, 0), on = 1;
    sockaddr_in address{AF_INET, htons(static_cast<uint16_t>(port)), {htonl(INADDR_LOOPBACK)}, {}};
    assert(fd >= 0 && connect(fd, (sockaddr*)&address, sizeof(address)) == 0);
    assert(setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &on, sizeof(on)) == 0);
    return fd;
}
static void write_all(int fd, const string &payload) {
    for (size_t i = 0; i < payload.size();) {
        ssize_t n = send(fd, payload.data() + i, payload.size() - i, MSG_NOSIGNAL);
        assert(n > 0);
        i += static_cast<size_t>(n);
    }
}
static void expect(int fd, const string &payload, string &actual) {
    actual.resize(payload.size());
    for (size_t i = 0; i < actual.size();) {
        ssize_t n = recv(fd, actual.data() + i, actual.size() - i, 0);
        assert(n > 0);
        i += static_cast<size_t>(n);
    }
    assert(actual == payload);
}
struct Batch { string request, expected; };
struct Stats { vector<long> latency; vector<int> increments; };
int main(int argc, char **argv) {
    assert(argc == 7);
    int port = atoi(argv[1]), conn = atoi(argv[3]), pipeline = atoi(argv[4]);
    int size = atoi(argv[5]), count = atoi(argv[6]);
    string mode = argv[2];
    constexpr int keys = 64;
    constexpr int period = 8 * keys;
    assert(count > 0 && count % period == 0 && period % pipeline == 0);
    bool hot = mode == "hot";
    assert(!hot || pipeline == 1);
    if (hot) {
        int fd = connect_to(port);
        string actual;
        write_all(fd, command({"SET", "shared-counter", "0"}));
        expect(fd, "+OK\r\n", actual);
        close(fd);
    }
    std::barrier sync(conn + 1);
    vector<Stats> stats(conn);
    vector<std::thread> threads;
    for (int id = 0; id < conn; ++id) threads.emplace_back([&, id] {
        int fd = connect_to(port);
        string actual;
        std::array<string, 2> values{string(size, static_cast<char>('a' + id)), string(size, static_cast<char>('A' + id))};
        std::array<string, 2> replies;
        for (int v = 0; v < 2; ++v) replies[v] = "$" + std::to_string(size) + "\r\n" + values[v] + "\r\n";
        std::array<int, keys> version{};
        std::array<string, keys> names;
        for (int k = 0; k < keys && !hot; ++k) {
            names[k] = "c" + std::to_string(id) + ":k" + std::to_string(k);
            write_all(fd, command({"SET", names[k], values[0]}));
            expect(fd, "+OK\r\n", actual);
        }
        vector<Batch> trace(period / pipeline);
        string hot_request = command({"INCR", "shared-counter"});
        if (!hot) for (int i = 0; i < period; ++i) {
            auto &step = trace[i / pipeline];
            int k = (i * 29 + id) % keys, pass = i / keys;
            // Each key is written twice per 8 full traversals in mixed, and eight times in set.
            bool write = mode == "set" || (mode == "mix" && (k + pass) % 4 == 0);
            if (write) {
                version[k] ^= 1;
                step.request += command({"SET", names[k], values[version[k]]});
                step.expected += "+OK\r\n";
            } else {
                step.request += command({"GET", names[k]});
                step.expected += replies[version[k]];
            }
        }
        assert(std::all_of(version.begin(), version.end(), [](int v){return v == 0;}));
        auto &s = stats[id];
        s.latency.reserve(count / pipeline);
        if (hot) s.increments.reserve(period + count);
        auto batch = [&](int i) {
            if (!hot) {
                auto &b = trace[(i % period) / pipeline];
                write_all(fd, b.request);
                expect(fd, b.expected, actual);
            } else {
                write_all(fd, hot_request);
                char line[64];
                size_t used = 0;
                while (used < 2 || line[used - 2] != '\r' || line[used - 1] != '\n') {
                    auto n = recv(fd, line + used, sizeof(line) - used, 0);
                    assert(n > 0);
                    used += static_cast<size_t>(n);
                    assert(used < sizeof(line));
                }
                line[used - 2] = 0;
                char *end;
                assert(line[0] == ':');
                long v = strtol(line + 1, &end, 10);
                assert(*end == 0 && v > 0 && v <= (count + period) * conn);
                s.increments.push_back(static_cast<int>(v));
            }
        };
        for (int i = 0; i < period; i += pipeline) batch(i);
        sync.arrive_and_wait(); sync.arrive_and_wait();
        for (int i = 0; i < count; i += pipeline) {
            auto start = Clock::now();
            batch(i);
            s.latency.push_back(std::chrono::duration_cast<NS>(Clock::now() - start).count());
        }
        sync.arrive_and_wait(); sync.arrive_and_wait();
        if (!hot) for (auto &key : names) {
            write_all(fd, command({"GET", key}));
            expect(fd, replies[0], actual);
        }
        close(fd);
    });
    sync.arrive_and_wait();
    puts("READY"); fflush(stdout); assert(getchar() == '\n');
    auto start = Clock::now();
    sync.arrive_and_wait(); sync.arrive_and_wait();
    auto elapsed = std::chrono::duration_cast<NS>(Clock::now() - start).count();
    puts("DONE"); fflush(stdout); assert(getchar() == '\n');
    sync.arrive_and_wait();
    for (auto &t : threads) t.join();
    vector<long> latencies;
    vector<int> increments;
    for (auto &s : stats) {
        latencies.insert(latencies.end(), s.latency.begin(), s.latency.end());
        increments.insert(increments.end(), s.increments.begin(), s.increments.end());
    }
    if (hot) {
        std::sort(increments.begin(), increments.end());
        for (size_t i = 0; i < increments.size(); ++i) assert(increments[i] == static_cast<int>(i + 1));
        int fd = connect_to(port);
        auto value = std::to_string(increments.size());
        string actual;
        write_all(fd, command({"GET", "shared-counter"}));
        expect(fd, "$" + std::to_string(value.size()) + "\r\n" + value + "\r\n", actual);
        close(fd);
    }
    std::sort(latencies.begin(), latencies.end());
    auto q = [&](int p){ return latencies[(latencies.size() * p + 999) / 1000 - 1]; };
    printf("{\"ops\":%d,\"ns\":%ld,\"batch_p50_ns\":%ld,\"batch_p95_ns\":%ld,\"batch_p99_ns\":%ld,\"batch_p999_ns\":%ld,\"validated\":true}\n",
           conn * count, elapsed, q(500), q(950), q(990), q(999));
}
