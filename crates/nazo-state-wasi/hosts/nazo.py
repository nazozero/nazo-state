"""Embedded WASI Preview 1 Nazo-State reactor for Python and wasmtime."""

from threading import Lock

from wasmtime import Engine, FuncType, Linker, Module, Store as WasmStore, ValType, WasiConfig


class Store:
    """An independent volatile binary store. A successful get returns an owned bytearray."""

    def __init__(self, module_path):
        engine = Engine()
        self._state = WasmStore(engine)
        self._state.set_wasi(WasiConfig())
        self._lock = Lock()
        self._result = result = [None]
        module = Module.from_file(engine, str(module_path))
        linker = Linker(engine)
        linker.define_wasi()

        def emit(caller, pointer, length):
            start = pointer & 0xffffffff
            result[0] = caller.get("memory").read(caller, start, start + length)

        linker.define_func(
            "nazo", "emit", FuncType([ValType.i32(), ValType.i32()], []), emit,
            access_caller=True,
        )
        self._guest = linker.instantiate(self._state, module).exports(self._state)
        if "_initialize" in self._guest:
            self._guest["_initialize"](self._state)

    @staticmethod
    def _view(data):
        if not isinstance(data, (bytes, bytearray)):
            raise TypeError("expected bytes or bytearray")
        return memoryview(data)

    def _stage(self, export, data):
        if len(data) > 0x7fffffff:
            raise OverflowError("input exceeds WASM32 capacity")
        pointer = self._guest[export](self._state, len(data)) & 0xffffffff
        if not pointer:
            raise MemoryError("guest allocation failed")
        if data:
            # Copy straight from the Python buffer into the guest's input.
            # This view exists only until the next entry into the instance.
            guest = self._guest["memory"].get_buffer_ptr(self._state, len(data), pointer)
            memoryview(guest).cast("B")[:] = data

    def set(self, key, value):
        key, value = self._view(key), self._view(value)
        with self._lock:
            self._stage("nazo_key", key)
            self._stage("nazo_value", value)
            self._guest["nazo_set"](self._state)

    def get(self, key):
        key = self._view(key)
        with self._lock:
            self._stage("nazo_key", key)
            if not self._guest["nazo_get"](self._state):
                return None
            result, self._result[0] = self._result[0], None
            return result

    def delete(self, key):
        key = self._view(key)
        with self._lock:
            self._stage("nazo_key", key)
            return bool(self._guest["nazo_delete"](self._state))
