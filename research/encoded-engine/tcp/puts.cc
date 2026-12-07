// Closed-loop loopback client. Four connections send independent RESP SETs.
// A command is acknowledged and verified before its connection sends another.
#include <arpa/inet.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <unistd.h>
#include <algorithm>
#include <array>
#include <atomic>
#include <barrier>
#include <cassert>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <string>
#include <thread>
#include <vector>

using Stamp = long long;
static Stamp now() {
    return std::chrono::duration_cast<std::chrono::nanoseconds>(
        std::chrono::steady_clock::now().time_since_epoch()).count();
}
static void transfer(int fd, const std::string& frame) {
    for (size_t n = 0; n < frame.size();) {
        auto sent = send(fd, frame.data()+n, frame.size()-n, MSG_NOSIGNAL);
        assert(sent > 0);
        n += sent;
    }
    char reply[5];
    assert(recv(fd, reply, sizeof(reply), MSG_WAITALL) == sizeof(reply));
    assert(memcmp(reply, "+OK\r\n", sizeof(reply)) == 0);
}
int main(int argc, char** argv) {
    assert(argc==5);
    const int port=atoi(argv[1]), count=atoi(argv[2]);
    const bool shared=std::string(argv[3])=="shared", changing=std::string(argv[4])=="changing";
    std::array<std::thread,4> threads;
    std::array<std::vector<Stamp>,4> durations;
    std::array<Stamp,4> starts, ends;
    std::barrier ready(4);
    for (int i=0; i<4; i++) {
        threads[i]=std::thread([&,i] {
            cpu_set_t cpus; CPU_ZERO(&cpus); CPU_SET(4+i,&cpus);
            assert(!pthread_setaffinity_np(pthread_self(),sizeof(cpus),&cpus));
            const int fd=socket(AF_INET,SOCK_STREAM,0);
            sockaddr_in addr{AF_INET,htons(static_cast<uint16_t>(port)),{htonl(INADDR_LOOPBACK)},{}};
            assert(fd>=0 && connect(fd,(sockaddr*)&addr,sizeof(addr))==0);
            int on=1; assert(setsockopt(fd,IPPROTO_TCP,TCP_NODELAY,&on,sizeof(on))==0);
            std::string key=shared ? "shared" : std::string("key___")+char('a'+i);
            std::string frame="*3\r\n$3\r\nSET\r\n$"+std::to_string(key.size())+"\r\n"+key+"\r\n$16384\r\n";
            const size_t pos=frame.size(); frame.append(16384,'v'); frame.append("\r\n");
            durations[i].resize(count);
            for(int j=0;j<32;j++) transfer(fd,frame);
            ready.arrive_and_wait();
            starts[i]=now();
            for(int j=0;j<count;j++){
                if (changing) {
                    const uint64_t seq=uint64_t(j)*4+i;
                    memcpy(frame.data()+pos,&seq,sizeof(seq));
                }
                const auto sent=now(); transfer(fd,frame); durations[i][j]=now()-sent;
            }
            ends[i]=now(); close(fd);
        });
    }
    for(auto& thread:threads)thread.join();
    std::vector<Stamp> all;
    for(auto& d:durations)all.insert(all.end(),d.begin(),d.end());
    std::sort(all.begin(),all.end());
    auto q=[&](int permille){return all[(all.size()*permille+999)/1000-1];};
    const auto elapsed=*std::max_element(ends.begin(),ends.end())-*std::min_element(starts.begin(),starts.end());
    printf("{\"ops\":%zu,\"elapsed_ns\":%lld,\"p50_ns\":%lld,\"p95_ns\":%lld,\"p99_ns\":%lld,\"p999_ns\":%lld}\n",all.size(),elapsed,q(500),q(950),q(990),q(999));
}
