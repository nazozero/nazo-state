"""Pure request preparation and conservative allocations; no product or timing."""
import sys

SHAPES = ('ordinary', 'attribute', 'streamed', 'chunked', 'combo')
USIZE_MAX = 2 * sys.maxsize + 1


def checked(value):
    if not isinstance(value, int) or not 0 <= value <= USIZE_MAX:
        raise ValueError('request preparation allocation estimate exceeds usize')
    return value


def add(*values):
    return checked(sum(checked(value) for value in values))


def mul(first, second):
    return checked(checked(first) * checked(second))


def overhead(shape, argc):
    if shape not in SHAPES:
        raise ValueError('unknown request shape')
    return add(64 if shape in ('attribute', 'combo') else 0,
               8 if shape in ('streamed', 'combo') else 0,
               mul(64, argc) if shape in ('chunked', 'combo') else 0)


def encode(arguments, shape):
    """Reference encoding used only by finite correctness/static preparation."""
    if shape not in SHAPES:
        raise ValueError('unknown request shape')
    arguments = tuple(arguments)
    out = bytearray()
    if shape in ('attribute', 'combo'):
        out += b'|1\r\n+source\r\n+session-c\r\n'
    streamed = shape in ('streamed', 'combo')
    out += b'*?\r\n' if streamed else b'*%d\r\n' % len(arguments)
    for value in arguments:
        if not isinstance(value, bytes):
            raise TypeError('request arguments must be exact bytes')
        if shape in ('chunked', 'combo'):
            out += b'$?\r\n'
            middle = (len(value) + 1) // 2
            for chunk in (value[:middle], value[middle:]):
                if chunk:
                    out += b';%d\r\n' % len(chunk) + chunk + b'\r\n'
            out += b';0\r\n'
        else:
            out += b'$%d\r\n' % len(value) + value + b'\r\n'
    if streamed:
        out += b'.\r\n'
    return bytes(out)


def scalar_bound(n, q, value, resident, key_min, owner_bytes, shape):
    add(n, q, value, resident, key_min, owner_bytes)
    if min(n, q, value) <= 0 or n % q or resident < n:
        raise ValueError('invalid scalar request geometry')
    key_bytes = max(key_min, add(owner_bytes, 1, max(7, len(str(resident-1)))))
    frames = add(mul(8, n), 128)
    frame_bound = add(mul(2, key_bytes), mul(2, value), 512, overhead(shape, 3))
    estimated = add(1024*1024, mul(4, mul(frames, frame_bound)))
    return dict(bytes_per_client=estimated, frame_slots_upper=frames,
                bytes_per_frame_upper=frame_bound, key_bytes_upper=key_bytes,
                fixed_bytes=1024*1024, vec_growth_margin=4)


def mget_extension_bound(n, width, resident, shape):
    groups, stream = (n-1)//width+1, min(resident-n, 64)
    raw_extra = add(mul(n, add(overhead(shape, 3), overhead(shape, width+1), overhead(shape, 2))),
                    mul(groups, overhead(shape, width+1)), mul(stream, overhead(shape, 3)))
    return dict(raw_extension_bytes=raw_extra, extension_bytes=mul(4, raw_extra))


def plans(args, original_mget_bound):
    shape = args.request_shape
    if shape not in SHAPES:
        raise ValueError('unknown request shape')
    if shape != 'ordinary' and args.resp_version != 3:
        raise ValueError('extended requests require RESP3 negotiation')
    budget = mul(args.max_driver_mib, 1024*1024)
    result = {}
    if len(args.workloads) != 1:
        raise ValueError('freeze one workload per request-memory plan')
    for surface in args.surfaces:
        if surface not in ('tcp', 'tcp4'):
            raise ValueError('the restored panel is TCP-only')
        clients = 4 if surface == 'tcp4' else 1
        n = args.tcp4_keys if clients == 4 else args.keys
        value = args.tcp4_value_bytes if clients == 4 else args.value_bytes
        resident = args.resident_keys or n
        owner_bytes = len(f'c{clients-1}:'.encode()) if clients > 1 else 0
        if args.workloads == ['mget']:
            plan = original_mget_bound(n, args.pipeline, args.mget_keys, value,
                                       resident, args.key_bytes, owner_bytes)
            extra = mget_extension_bound(n, args.mget_keys, resident, shape)
            plan = {**plan, **extra, 'bytes_per_client': add(plan['bytes_per_client'], extra['extension_bytes'])}
        elif args.workloads[0] in ('get', 'set', 'mixed50'):
            plan = scalar_bound(n, args.pipeline, value, resident, args.key_bytes, owner_bytes, shape)
        else:
            raise ValueError('request-memory guard covers declared GET/SET/MIX50/MGET only')
        total = mul(clients, plan['bytes_per_client'])
        if total > budget:
            raise ValueError(f'prepared request allocation budget exceeded: {total} > {budget}; no geometry changed')
        result[surface] = dict(plan, request_shape=shape, clients=clients, total_bytes=total,
                               budget_bytes_total=budget, budget_bytes_per_client=budget//clients,
                               interpretation='conservative preparation allocation guard, not measured RSS or allocator usable bytes')
    return result
