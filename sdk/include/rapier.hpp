#pragma once
#include <zeus.hpp>
#include <rapier/rapier2d.h>
#include <rapier/rapier3d.h>

// All slices are copied during submission. Await a future to get an owned
// ticket and check the status of each command before using its result.
namespace zeus::physics {
using Command = ZpCommand;
using BodyState = ZpBodyState;
using ResultRecord = ZpResultRecord;
using Frame = ZpFrame;
using Event = ZpEvent;
using Particle = ZpParticle;
using Line = ZpLine;
using Contact = ZpContact;
template<unsigned D> class World;
template<unsigned D> class Ticket {
    ZpTicket id = 0;
    friend class World<D>;
    explicit Ticket(ZpTicket value) : id(value) {}
    static Future<Ticket> await(ZpTicket value) {
        return {zeusPhysicsPromise(D, value), [](WebPromise p) -> Result<Ticket> {
            auto t = zeusPhysicsTakeTicket(p, D);
            if (!t) return std::unexpected(WEB_INVALID);
            return Ticket(t);
        }};
    }
  public:
    Ticket(Ticket &&t) noexcept : id(std::exchange(t.id, 0)) {}
    Ticket &operator=(Ticket &&t) noexcept { std::swap(id, t.id); return *this; }
    ~Ticket() {
        if (id) {
            const uint64_t a = id;
            zeusPhysicsCall(D, ZP_CALL_RELEASE, &a, 1);
        }
    }
    uint32_t results(std::span<ResultRecord> out) const {
        const uint64_t a[] = {id, uintptr_t(out.data()), out.size()};
        return zeusPhysicsValue(D, ZP_CALL_RESULTS, a, 3);
    }
    World<D> restore() const {
        const uint64_t a = id;
        return World<D>(zeusPhysicsValue(D, ZP_CALL_RESTORE, &a, 1));
    }
};

template<unsigned D> class World {
    static_assert(D == 2 || D == 3);
    uint32_t id;
    friend class Ticket<D>;
    explicit World(uint32_t value) : id(value) {}
    template<class T> uint32_t stream(uint32_t op, Frame &info, std::span<T> out) const {
        const uint64_t a[] = {id, uintptr_t(&info), uintptr_t(out.data()), out.size()};
        return zeusPhysicsValue(D, op, a, 4);
    }
  public:
    World() : id(zeusPhysicsValue(D, ZP_CALL_NEW, nullptr, 0)) {}
    World(World &&w) noexcept : id(std::exchange(w.id, 0)) {}
    World &operator=(World &&w) noexcept { std::swap(id, w.id); return *this; }
    explicit operator bool() const { return id != 0; }
    ~World() {
        if (id) {
            const uint64_t a = id;
            zeusPhysicsCall(D, ZP_CALL_FREE, &a, 1);
        }
    }
    Future<Ticket<D>> submit(std::span<const Command> commands,
                             std::span<const float> data = {}, uint32_t steps = 0) const {
        const uint64_t a[] = {id, uintptr_t(commands.data()), commands.size(),
                              uintptr_t(data.data()), data.size(), steps};
        return Ticket<D>::await(zeusPhysicsValue(D, ZP_CALL_SUBMIT, a, 6));
    }
    Future<Ticket<D>> run(uint32_t hz) const {
        Command cmd{};
        cmd.op = hz ? ZP_OP_RUN : ZP_OP_PAUSE;
        cmd.a = hz;
        return submit({&cmd, 1});
    }
    Future<Ticket<D>> pause() const { return run(0); }
    Future<Ticket<D>> step(uint32_t ticks = 1) const { return submit({}, {}, ticks); }
    Future<Ticket<D>> flush() const { return step(0); }
    Future<Ticket<D>> snapshot() const {
        const uint64_t a = id;
        return Ticket<D>::await(zeusPhysicsValue(D, ZP_CALL_CAPTURE, &a, 1));
    }
    Future<Ticket<D>> setHook(ZpHook fn, void *arg = nullptr) const {
        return Ticket<D>::await(zeusPhysicsSetHook(D, id, fn, arg));
    }
    uint32_t read(Frame &frame, std::span<BodyState> out) const { return stream(ZP_CALL_READ, frame, out); }
    uint32_t lines(Frame &frame, std::span<Line> out) const { return stream(ZP_CALL_LINES, frame, out); }
    uint32_t particles(Frame &frame, std::span<Particle> out) const { return stream(ZP_CALL_PARTICLES, frame, out); }
    uint32_t events(std::span<Event> out) const {
        const uint64_t a[] = {id, uintptr_t(out.data()), out.size()};
        return zeusPhysicsValue(D, ZP_CALL_EVENTS, a, 3);
    }
    static void interpolate(const BodyState &s, float alpha, float (&p)[4], float (&q)[4]) {
        zeusPhysicsInterpolate(D, &s, alpha, p, q);
    }
};
}
namespace zeus::rapier2d {
using World = physics::World<2>;
using Ticket = physics::Ticket<2>;
using Vector = R2Vector;
using RigidBodyDesc = R2RigidBodyDesc;
using ColliderDesc = R2ColliderDesc;
}
namespace zeus::rapier3d {
using World = physics::World<3>;
using Ticket = physics::Ticket<3>;
using Vector = R3Vector;
using RigidBodyDesc = R3RigidBodyDesc;
using ColliderDesc = R3ColliderDesc;
}
