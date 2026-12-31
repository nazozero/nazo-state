"""Three-primary fixture for cluster compatibility scenarios."""
import subprocess

from persistence import plain, redis_server
from streams import server
from topology import free_port, free_ports, wait_for


def primary_ports(stack, args, root, implementation, mode, *, extra_args=(), paired_ports=False):
    # Yield each port immediately so callers can open clients before creating the cluster.
    for node in range(3):
        directory = root / str(node)
        directory.mkdir()
        # Search reserves both endpoints together. Other scenarios let the server bind its own.
        port, bus = free_ports(2) if paired_ports else (None, free_port())
        extra = ['--cluster-enabled', 'yes', '--cluster-bus-port-protected-mode', 'no',
                 '--cluster-port', str(bus), '--cluster-node-timeout', '1000',
                 '--cluster-config-file', str(directory / 'nodes.conf'), *extra_args]
        if implementation == 'redis':
            instance = redis_server(args, directory, extra_args=extra, port=port)
        else:
            instance = server(args.nazo_server, directory, mode, extra_args=extra, port=port or 0)
        yield stack.enter_context(instance)


def create_cluster(args, ports):
    created = subprocess.run([str(args.redis_server.parent / 'redis-cli'), '--cluster', 'create',
                              *[f'127.0.0.1:{port}' for port in ports], '--cluster-replicas', '0', '--cluster-yes'],
                             stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=35)
    assert created.returncode == 0, created.stdout.decode()


def wait_for_cluster(clients):
    wait_for(lambda: all('cluster_state:ok' in plain(c.request('CLUSTER', 'INFO')) for c in clients))
