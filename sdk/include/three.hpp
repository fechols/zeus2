#pragma once
// Three.js r188 for Zeus cartridges. See sdk/three.md for the supported surface.
#include <zeus.hpp>
#include <zeus_three.h>
#include <algorithm>
#include <array>
#include <cmath>
#include <map>
#include <numbers>

namespace THREE {
template <class T> using Ref = std::shared_ptr<T>;
template <class T, class... A> Ref<T> make(A &&...args) { return std::make_shared<T>(std::forward<A>(args)...); }
using Texture = zeus::gpu::Texture;
inline WGPUTexture raw(const Ref<Texture> &t) { return t ? t->get() : nullptr; }
constexpr auto FrontSide = 0, DoubleSide = 2;
constexpr auto LoopOnce = ZEUS_THREE_ONCE, LoopRepeat = ZEUS_THREE_REPEAT, LoopPingPong = ZEUS_THREE_PING_PONG;

struct Color {
    uint32_t hex;
    constexpr Color(uint32_t value = 0xffffff) : hex(value) {}
    Color &setHex(uint32_t value) {
        hex = value;
        return *this;
    }
    uint32_t getHex() const { return hex; }
};
struct Matrix4 {
    std::array<float, 16> elements{1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1};
    Matrix4 &multiply(const Matrix4 &other) {
        auto a = elements, b = other.elements;
        for (int i = 0; i < 16; i++) {
            elements[i] = 0;
            for (int j = 0; j < 4; j++)
                elements[i] += a[i % 4 + j * 4] * b[i / 4 * 4 + j];
        }
        return *this;
    }
};
struct Vector2 {
    float x{}, y{};
    Vector2 &set(float a, float b) {
        x = a;
        y = b;
        return *this;
    }
};
struct Vector3 {
    float x{}, y{}, z{};
    bool operator==(const Vector3 &) const = default;
    Vector3 &set(float a, float b, float c) {
        x = a;
        y = b;
        z = c;
        return *this;
    }
    Vector3 &setScalar(float s) { return set(s, s, s); }
    Vector3 &add(const Vector3 &v) { return set(x + v.x, y + v.y, z + v.z); }
    Vector3 &sub(const Vector3 &v) { return set(x - v.x, y - v.y, z - v.z); }
    Vector3 &multiplyScalar(float s) { return set(x * s, y * s, z * s); }
    float dot(const Vector3 &v) const { return x * v.x + y * v.y + z * v.z; }
    float length() const { return std::sqrt(dot(*this)); }
    Vector3 &normalize() {
        float n = length();
        return n ? multiplyScalar(1 / n) : *this;
    }
    Vector3 &applyMatrix4(const Matrix4 &m) {
        auto at = [&](int i) {
            const auto &e = m.elements;
            return e[i] * x + e[4 + i] * y + e[8 + i] * z + e[12 + i];
        };
        float w = at(3);
        return set(at(0) / w, at(1) / w, at(2) / w);
    }
    void write(float out[3]) const {
        out[0] = x;
        out[1] = y;
        out[2] = z;
    }
};
using Euler = Vector3;
struct Quaternion {
    float x{}, y{}, z{}, w{1};
    bool operator==(const Quaternion &) const = default;
    Quaternion &set(float a, float b, float c, float d) {
        x = a;
        y = b;
        z = c;
        w = d;
        return *this;
    }
    Quaternion &setFromAxisAngle(const Vector3 &axis, float angle) {
        float s = std::sin(angle / 2);
        return set(axis.x * s, axis.y * s, axis.z * s, std::cos(angle / 2));
    }
};

namespace detail {
// The Object3D properties are two views of one rotation. Keep standalone
// Euler and Quaternion values independent, including when cloning a node.
struct Rotation {
    float angles[3]{}, q[4]{0, 0, 0, 1};
    bool useQuaternion{};
    void changed(bool quaternion) {
        useQuaternion = quaternion;
        if (quaternion)
            zeusThreeEulerFromQuaternion(q, angles);
        else
            zeusThreeQuaternionFromEuler(angles, q);
    }
};
template <bool Q> class Axis {
    Ref<Rotation> state;
    int i;
    float &value() const { return Q ? state->q[i] : state->angles[i]; }

  public:
    Axis(Ref<Rotation> r, int index) : state(std::move(r)), i(index) {}
    Axis(const Axis &) = default;
    operator float() const { return value(); }
    Axis &operator=(float f) {
        value() = f;
        state->changed(Q);
        return *this;
    }
    Axis &operator=(const Axis &a) { return *this = float(a); }
    Axis &operator+=(float f) { return *this = value() + f; }
    Axis &operator-=(float f) { return *this = value() - f; }
    Axis &operator*=(float f) { return *this = value() * f; }
    Axis &operator/=(float f) { return *this = value() / f; }
};
class ObjectEuler {
    Ref<Rotation> r;

  public:
    Axis<false> x, y, z;
    explicit ObjectEuler(Ref<Rotation> s) : r(s), x(s, 0), y(s, 1), z(s, 2) {}
    ObjectEuler(const ObjectEuler &) = default;
    ObjectEuler &set(float a, float b, float c) {
        r->angles[0] = a;
        r->angles[1] = b;
        r->angles[2] = c;
        r->changed(false);
        return *this;
    }
    ObjectEuler &operator=(const Euler &v) { return set(v.x, v.y, v.z); }
    ObjectEuler &operator=(const ObjectEuler &v) { return set(v.x, v.y, v.z); }
    operator Euler() const { return {x, y, z}; }
};
class ObjectQuaternion {
    Ref<Rotation> r;

  public:
    Axis<true> x, y, z, w;
    explicit ObjectQuaternion(Ref<Rotation> s) : r(s), x(s, 0), y(s, 1), z(s, 2), w(s, 3) {}
    ObjectQuaternion(const ObjectQuaternion &) = default;
    ObjectQuaternion &set(float a, float b, float c, float d) {
        r->q[0] = a;
        r->q[1] = b;
        r->q[2] = c;
        r->q[3] = d;
        r->changed(true);
        return *this;
    }
    ObjectQuaternion &setFromAxisAngle(const Vector3 &v, float a) {
        return *this = Quaternion{}.setFromAxisAngle(v, a);
    }
    ObjectQuaternion &operator=(const Quaternion &q) { return set(q.x, q.y, q.z, q.w); }
    ObjectQuaternion &operator=(const ObjectQuaternion &q) { return set(q.x, q.y, q.z, q.w); }
    operator Quaternion() const { return {x, y, z, w}; }
};
} // namespace detail

struct BufferAttribute {
    std::vector<float> array;
    unsigned itemSize;
};
using Float32BufferAttribute = BufferAttribute;
class BufferGeometry {
    std::map<std::string, BufferAttribute> attributes;
    std::vector<uint32_t> indices;
    zeus::Handle<ZeusThree, zeusThreeRelease> geometry;

  protected:
    explicit BufferGeometry(ZeusThree h) : geometry(h) {}

  public:
    BufferGeometry() = default;
    static Ref<BufferGeometry> imported(ZeusThree mesh) {
        return Ref<BufferGeometry>(new BufferGeometry(zeusThreeRetain(mesh)));
    }
    BufferGeometry &setAttribute(std::string name, BufferAttribute attribute) {
        attributes[std::move(name)] = std::move(attribute);
        geometry = {};
        return *this;
    }
    BufferGeometry &setIndex(std::vector<uint32_t> values) {
        indices = std::move(values);
        geometry = {};
        return *this;
    }
    ZeusThree source() {
        if (!geometry) {
            auto &pos = attributes["position"];
            if (pos.itemSize != 3 || pos.array.empty() || pos.array.size() % 3)
                return 0;
            auto n = pos.array.size() / 3;
            for (auto [key, count] : {std::pair{"normal", 3u}, {"uv", 2u}, {"color", 4u}}) {
                if (auto it = attributes.find(key);
                    it != attributes.end() && (it->second.array.size() != n * count || it->second.itemSize != count))
                    return 0;
            }
            auto data = [&](const char *key) {
                auto it = attributes.find(key);
                return it == attributes.end() ? nullptr : it->second.array.data();
            };
            geometry = decltype(geometry)(zeusThreeGeometry(pos.array.data(), n, indices.data(), indices.size(),
                                                            data("normal"), data("uv"), data("color")));
        }
        return geometry.get();
    }
    ZeusThree instantiate() { return source() ? zeusThreeClone(geometry.get()) : 0; }
};
struct BoxGeometry : BufferGeometry {
    BoxGeometry(float width = 1, float height = 1, float depth = 1)
        : BufferGeometry(zeusThreePrimitive(ZEUS_THREE_BOX, width, height, depth, 0, 0)) {}
};
struct PlaneGeometry : BufferGeometry {
    PlaneGeometry(float width = 1, float height = 1)
        : BufferGeometry(zeusThreePrimitive(ZEUS_THREE_PLANE, width, height, 0, 0, 0)) {}
};
struct SphereGeometry : BufferGeometry {
    SphereGeometry(float radius = 1, float widthSegments = 32, float heightSegments = 16)
        : BufferGeometry(zeusThreePrimitive(ZEUS_THREE_SPHERE, radius, widthSegments, heightSegments, 0, 0)) {}
};
struct CylinderGeometry : BufferGeometry {
    CylinderGeometry(float top = 1, float bottom = 1, float height = 1, float segments = 32, float rows = 1)
        : BufferGeometry(zeusThreePrimitive(ZEUS_THREE_CYLINDER, top, bottom, height, segments, rows)) {}
};
struct ConeGeometry : BufferGeometry {
    ConeGeometry(float radius = 1, float height = 1, float segments = 32, float rows = 1)
        : BufferGeometry(zeusThreePrimitive(ZEUS_THREE_CONE, radius, height, segments, rows, 0)) {}
};
struct TorusGeometry : BufferGeometry {
    TorusGeometry(float radius = 1, float tube = .4f, float radialSegments = 12, float tubularSegments = 48)
        : BufferGeometry(zeusThreePrimitive(ZEUS_THREE_TORUS, radius, tube, radialSegments, tubularSegments, 0)) {}
};

struct Material {
    Color color{}, emissive{0};
    float metalness{}, roughness{1}, opacity{1}, alphaTest{};
    bool transparent{};
    int side{FrontSide};
    Ref<Texture> map, normalMap, roughnessMap, metalnessMap, emissiveMap, aoMap;
    bool basic{};
    float normalScale{1}, aoMapIntensity{1};
    std::string name;
};
struct MeshStandardMaterial : Material {
    explicit MeshStandardMaterial(Material params = {}) : Material(params) {}
};
struct MeshBasicMaterial : Material {
    explicit MeshBasicMaterial(Material params = {}) : Material(params) { basic = true; }
};

class Object3D {
    Ref<detail::Rotation> orientation = make<detail::Rotation>();
    void unlink(Object3D *child) {
        child->parent = nullptr;
        std::erase_if(children, [=](auto &v) { return v.get() == child; });
    }

  protected:
    uint32_t kind;
    Object3D(uint32_t type, ZeusThree owned) : kind(type), id(owned) {}
    friend class WebGPURenderer;
    friend struct GLTFLoader;
    virtual Object3D *lightTarget() const { return nullptr; }
    virtual void write(ZeusThreeProperties &p) const {}
    virtual Ref<Object3D> duplicate() const { return Ref<Object3D>(new Object3D(kind, zeusThreeClone(id))); }

  public:
    const ZeusThree id;
    const bool isMesh = kind == ZEUS_THREE_MESH || kind == ZEUS_THREE_SKINNED_MESH;
    const bool isBone = kind == ZEUS_THREE_BONE;
    const bool isSkinnedMesh = kind == ZEUS_THREE_SKINNED_MESH;
    std::string name;
    Vector3 position, scale{1, 1, 1};
    detail::ObjectEuler rotation{orientation};
    detail::ObjectQuaternion quaternion{orientation};
    Matrix4 matrixWorld;
    bool visible{true}, castShadow{}, receiveShadow{};
    Object3D *parent{};
    std::vector<Ref<Object3D>> children;
    explicit Object3D(uint32_t type = ZEUS_THREE_GROUP) : Object3D(type, zeusThreeCreate(type)) {}
    Object3D(const Object3D &) = delete;
    virtual ~Object3D() {
        for (auto &c : children)
            c->parent = nullptr;
        zeusThreeRelease(id);
    }
    Object3D &add(Ref<Object3D> child) {
        if (!child || !child->id || !id || !zeusThreeAdd(id, child->id))
            return *this;
        if (child->parent)
            child->parent->unlink(child.get());
        child->parent = this;
        children.push_back(std::move(child));
        return *this;
    }
    Object3D &remove(Ref<Object3D> child) {
        if (child && child->parent == this && zeusThreeRemove(id, child->id))
            unlink(child.get());
        return *this;
    }
    template <class F> void traverse(F &&visit) {
        visit(*this);
        for (auto &c : children)
            c->traverse(visit);
    }
    Object3D *getObjectByName(std::string_view key) {
        if (name == key)
            return this;
        for (auto &c : children)
            if (auto *found = c->getObjectByName(key))
                return found;
        return nullptr;
    }
    Ref<Object3D> clone(bool recursive = true) const {
        auto c = duplicate();
        c->name = name;
        c->position = position;
        c->scale = scale;
        *c->orientation = *orientation;
        c->visible = visible;
        c->castShadow = castShadow;
        c->receiveShadow = receiveShadow;
        if (recursive)
            for (auto &child : children)
                c->add(child->clone());
        return c;
    }
    void lookAt(float x, float y, float z) {
        std::vector<ZeusThreeProperties> ancestors;
        for (Object3D *n = this; n; n = n->parent)
            ancestors.push_back(n->properties());
        float q[4];
        if (zeusThreeUpdate(ancestors.data(), ancestors.size()) && zeusThreeLookAt(id, x, y, z, q)) {
            quaternion.set(q[0], q[1], q[2], q[3]);
        }
    }
    ZeusThreeProperties properties() {
        ZeusThreeProperties p{};
        p.id = id;
        p.flags = (visible ? ZEUS_THREE_VISIBLE : 0) | (castShadow ? ZEUS_THREE_CAST : 0) |
                  (receiveShadow ? ZEUS_THREE_RECEIVE : 0) | (orientation->useQuaternion ? ZEUS_THREE_QUATERNION : 0);
        position.write(p.position);
        scale.write(p.scale);
        std::copy_n(orientation->angles, 3, p.rotation);
        std::copy_n(orientation->q, 4, p.quaternion);
        p.color = 0xffffff;
        p.params[0] = p.params[2] = 1;
        write(p);
        return p;
    }
    void readTransform(const ZeusThreeProperties &p) {
        position.set(p.position[0], p.position[1], p.position[2]);
        scale.set(p.scale[0], p.scale[1], p.scale[2]);
        quaternion.set(p.quaternion[0], p.quaternion[1], p.quaternion[2], p.quaternion[3]);
    }
    // Send edits before sampling. Read animated local channels back so the
    // next render cannot overwrite them with the previous frame's transforms.
    void animate(uint32_t op, uint32_t clip, uint32_t other, double value) {
        std::vector<ZeusThreeProperties> data;
        std::vector<ZeusThree> ids;
        traverse([&](Object3D &o) {
            ids.push_back(o.id);
            data.push_back(o.properties());
        });
        if (zeusThreeUpdate(data.data(), data.size()) && zeusThreeAnimate(id, op, clip, other, value) &&
            zeusThreeRead(ids.data(), ids.size(), data.data())) {
            size_t i = 0;
            traverse([&](Object3D &o) { o.readTransform(data[i++]); });
        }
    }
    void updateMatrixWorld(bool force = false) {
        std::vector<ZeusThreeProperties> data;
        std::vector<ZeusThree> ids;
        traverse([&](Object3D &o) {
            ids.push_back(o.id);
            data.push_back(o.properties());
        });
        std::vector<float> matrices(16 * ids.size());
        if (zeusThreeUpdate(data.data(), data.size()) &&
            zeusThreeWorldMatrices(ids.data(), ids.size(), matrices.data())) {
            size_t index = 0;
            traverse([&](Object3D &o) {
                std::copy_n(matrices.data() + index, 16, o.matrixWorld.elements.begin());
                index += 16;
            });
        }
    }
    Vector3 &getWorldPosition(Vector3 &out) {
        Object3D *root = this;
        while (root->parent)
            root = root->parent;
        root->updateMatrixWorld();
        return out.set(0, 0, 0).applyMatrix4(matrixWorld);
    }
};
struct Box3 {
    Vector3 min{INFINITY, INFINITY, INFINITY}, max{-INFINITY, -INFINITY, -INFINITY};
    Box3 &setFromObject(Object3D &node) {
        auto *root = &node;
        while (root->parent)
            root = root->parent;
        std::vector<ZeusThreeProperties> data;
        root->traverse([&](Object3D &o) { data.push_back(o.properties()); });
        float out[6];
        *this = Box3{};
        if (zeusThreeUpdate(data.data(), data.size()) && zeusThreeBounds(node.id, out)) {
            min.set(out[0], out[1], out[2]);
            max.set(out[3], out[4], out[5]);
        }
        return *this;
    }
    bool isEmpty() const { return min.x > max.x || min.y > max.y || min.z > max.z; }
    Vector3 &getCenter(Vector3 &out) const {
        return isEmpty() ? out.setScalar(0) : (out = min).add(max).multiplyScalar(.5f);
    }
    Vector3 &getSize(Vector3 &out) const { return isEmpty() ? out.setScalar(0) : (out = max).sub(min); }
};
struct Group : Object3D {
    Group() = default;
    explicit Group(ZeusThree owned) : Object3D(ZEUS_THREE_GROUP, owned) {}
};
struct Scene : Object3D {
    Color background{0};
    Ref<Texture> environment;
    float environmentIntensity{1};
    Scene() : Object3D(ZEUS_THREE_SCENE) {}
    void write(ZeusThreeProperties &p) const override {
        p.color = background.hex;
        p.maps[0] = raw(environment);
        p.params[0] = environmentIntensity;
    }
    Ref<Object3D> duplicate() const override {
        auto s = make<Scene>();
        s->background = background;
        s->environment = environment;
        s->environmentIntensity = environmentIntensity;
        return s;
    }
};
struct Mesh : Object3D {
    Ref<BufferGeometry> geometry;
    Ref<Material> material;
    mutable ZeusThree boundGeometry{};
    Mesh(uint32_t kind, ZeusThree owned, Ref<Material> m)
        : Object3D(kind, owned), geometry(BufferGeometry::imported(owned)), material(std::move(m)),
          boundGeometry(owned) {}
    explicit Mesh(Ref<BufferGeometry> g, Ref<Material> m = make<MeshBasicMaterial>())
        : Object3D(ZEUS_THREE_MESH, g ? g->instantiate() : 0), geometry(g), material(m),
          boundGeometry(g ? g->source() : 0) {}
    void write(ZeusThreeProperties &p) const override {
        if (auto source = geometry ? geometry->source() : 0; source && source != boundGeometry) {
            if (zeusThreeSetGeometry(id, source))
                boundGeometry = source;
        }
        if (!material)
            return;
        auto &m = *material;
        p.color = m.color.hex;
        p.secondary = m.emissive.hex;
        if (m.basic)
            p.flags |= ZEUS_THREE_BASIC;
        if (m.transparent)
            p.flags |= ZEUS_THREE_TRANSPARENT;
        if (m.side == DoubleSide)
            p.flags |= ZEUS_THREE_DOUBLE_SIDE;
        p.params[0] = m.opacity;
        p.params[1] = m.metalness;
        p.params[2] = m.roughness;
        p.params[3] = m.alphaTest;
        p.params[4] = m.normalScale;
        p.params[5] = m.aoMapIntensity;
        int i = 0;
        for (auto &t : {m.map, m.normalMap, m.roughnessMap, m.metalnessMap, m.emissiveMap, m.aoMap})
            p.maps[i++] = raw(t);
    }
    Ref<Object3D> duplicate() const override { return make<Mesh>(geometry, material); }
};

struct Camera : Object3D {
    using Object3D::Object3D;
    bool updateProjectionMatrix() {
        auto p = properties();
        return zeusThreeUpdate(&p, 1);
    }
};
struct PerspectiveCamera : Camera {
    float fov, aspect, near, far;
    PerspectiveCamera(float fov = 50, float aspect = 1, float near = .1f, float far = 2000)
        : Camera(ZEUS_THREE_PERSPECTIVE), fov(fov), aspect(aspect), near(near), far(far) {}
    void write(ZeusThreeProperties &p) const override {
        p.params[0] = fov;
        p.params[1] = aspect;
        p.params[2] = near;
        p.params[3] = far;
    }
    Ref<Object3D> duplicate() const override { return make<PerspectiveCamera>(fov, aspect, near, far); }
};
struct OrthographicCamera : Camera {
    float left, right, top, bottom, near, far;
    OrthographicCamera(float l = -1, float r = 1, float t = 1, float b = -1, float n = .1f, float f = 2000)
        : Camera(ZEUS_THREE_ORTHOGRAPHIC), left(l), right(r), top(t), bottom(b), near(n), far(f) {}
    void write(ZeusThreeProperties &p) const override {
        p.params[0] = left;
        p.params[1] = right;
        p.params[2] = top;
        p.params[3] = bottom;
        p.params[4] = near;
        p.params[5] = far;
    }
    Ref<Object3D> duplicate() const override { return make<OrthographicCamera>(left, right, top, bottom, near, far); }
};
struct Light : Object3D {
    Color color, groundColor;
    float intensity, distance{}, decay{2}, angle{std::numbers::pi_v<float> / 3};
    struct Shadow {
        float bias{}, extent{5};
        Vector2 mapSize{512, 512};
    } shadow;
    Ref<Object3D> target;
    Object3D *lightTarget() const override { return target.get(); }
    Light(uint32_t type, Color c, float power) : Object3D(type), color(c), intensity(power) {
        if (type == ZEUS_THREE_DIRECTIONAL || type == ZEUS_THREE_SPOT)
            target = make<Object3D>();
        if (target || type == ZEUS_THREE_HEMISPHERE)
            position.y = 1;
    }
    void write(ZeusThreeProperties &p) const override {
        p.color = color.hex;
        p.secondary = groundColor.hex;
        if (target)
            target->position.write(p.target);
        p.params[0] = intensity;
        p.params[1] = distance;
        p.params[2] = decay;
        p.params[3] = angle;
        p.params[4] = shadow.bias;
        p.params[5] = shadow.extent;
        p.params[6] = shadow.mapSize.x;
    }
    Ref<Object3D> duplicate() const override {
        auto l = make<Light>(kind, color, intensity);
        l->groundColor = groundColor;
        l->distance = distance;
        l->decay = decay;
        l->angle = angle;
        l->shadow = shadow;
        if (target)
            l->target = target->clone();
        return l;
    }
};
struct AmbientLight : Light {
    AmbientLight(Color color = {}, float intensity = 1) : Light(ZEUS_THREE_AMBIENT, color, intensity) {}
};
struct DirectionalLight : Light {
    DirectionalLight(Color color = {}, float intensity = 1) : Light(ZEUS_THREE_DIRECTIONAL, color, intensity) {}
};
struct HemisphereLight : Light {
    HemisphereLight(Color sky = {}, Color ground = {}, float intensity = 1)
        : Light(ZEUS_THREE_HEMISPHERE, sky, intensity) {
        groundColor = ground;
    }
};
struct PointLight : Light {
    PointLight(Color color = {}, float intensity = 1, float range = 0, float falloff = 2)
        : Light(ZEUS_THREE_POINT, color, intensity) {
        distance = range;
        decay = falloff;
    }
};
struct SpotLight : Light {
    SpotLight(Color color = {}, float intensity = 1, float range = 0, float cone = std::numbers::pi_v<float> / 3)
        : Light(ZEUS_THREE_SPOT, color, intensity) {
        distance = range;
        angle = cone;
    }
};

struct Bone : Object3D {
    Bone() : Object3D(ZEUS_THREE_BONE) {}
    explicit Bone(ZeusThree owned) : Object3D(ZEUS_THREE_BONE, owned) {}
    Ref<Object3D> duplicate() const override { return make<Bone>(zeusThreeClone(id)); }
};
struct Skeleton {
    std::vector<std::weak_ptr<Bone>> bones;
    Ref<Bone> getBoneByName(std::string_view name) const {
        for (auto &ref : bones) {
            if (auto b = ref.lock(); b && b->name == name)
                return b;
        }
        return {};
    }
};
struct SkinnedMesh : Mesh {
    Skeleton skeleton;
    SkinnedMesh(ZeusThree owned, Ref<Material> m) : Mesh(ZEUS_THREE_SKINNED_MESH, owned, std::move(m)) {}
    Ref<Object3D> duplicate() const override {
        auto copy = make<SkinnedMesh>(zeusThreeClone(id), material);
        copy->skeleton = skeleton;
        copy->geometry = geometry;
        return copy;
    }
};
struct AnimationClip {
    std::string name;
    uint32_t index;
};
struct GLTF {
    Ref<Group> scene;
    std::vector<AnimationClip> animations;
};
struct GLTFLoader {
  private:
    struct Import {
        std::map<uint32_t, Ref<Material>> materials;
        std::map<ZeusThree, Ref<Bone>> bones;
        std::vector<Ref<SkinnedMesh>> skins;
        Ref<Material> material(ZeusThree id, const ZeusThreeProperties &p) {
            auto &cached = materials[zeusThreeMaterialIndex(id)];
            if (cached)
                return cached;
            Material m;
            char name[1025]{};
            zeusThreeMaterialName(id, name, sizeof name);
            m.name = name;
            m.color = p.color;
            m.emissive = p.secondary;
            m.transparent = p.flags & ZEUS_THREE_TRANSPARENT;
            m.side = p.flags & ZEUS_THREE_DOUBLE_SIDE ? DoubleSide : FrontSide;
            m.opacity = p.params[0];
            m.metalness = p.params[1];
            m.roughness = p.params[2];
            m.alphaTest = p.params[3];
            m.normalScale = p.params[4];
            m.aoMapIntensity = p.params[5];
            size_t i = 0;
            for (auto *map : {&m.map, &m.normalMap, &m.roughnessMap, &m.metalnessMap, &m.emissiveMap, &m.aoMap}) {
                if (auto tex = p.maps[i++]) {
                    wgpuTextureAddRef(tex);
                    *map = make<Texture>(tex);
                }
            }
            if (p.flags & ZEUS_THREE_BASIC)
                cached = make<MeshBasicMaterial>(m);
            else
                cached = make<MeshStandardMaterial>(m);
            return cached;
        }
        Ref<Object3D> node(ZeusThree id) {
            ZeusThreeProperties p{};
            zeusThreeGet(id, &p);
            auto kind = zeusThreeKind(id);
            Ref<Object3D> obj;
            if (kind == ZEUS_THREE_BONE)
                obj = bones[id] = make<Bone>(id);
            else if (kind == ZEUS_THREE_SKINNED_MESH) {
                auto mesh = make<SkinnedMesh>(id, material(id, p));
                skins.push_back(mesh);
                obj = mesh;
            } else if (kind == ZEUS_THREE_MESH)
                obj = make<Mesh>(kind, id, material(id, p));
            else if (kind == ZEUS_THREE_GROUP)
                obj = make<Group>(id);
            else
                obj = Ref<Object3D>(new Object3D(kind, id));
            char name[1025]{};
            zeusThreeName(id, name, sizeof name);
            obj->name = name;
            obj->readTransform(p);
            for (uint32_t i = 0; auto child = zeusThreeChild(id, i++);) {
                auto next = node(zeusThreeRetain(child));
                next->parent = obj.get();
                obj->children.push_back(std::move(next));
            }
            return obj;
        }
        Ref<Group> scene(ZeusThree id) {
            auto root = std::static_pointer_cast<Group>(node(id));
            for (auto &mesh : skins) {
                for (uint32_t i = 0; auto bone = zeusThreeBone(mesh->id, i++);)
                    mesh->skeleton.bones.push_back(bones.at(bone));
            }
            root->updateMatrixWorld();
            return root;
        }
    };

  public:
    zeus::Future<GLTF> loadAsync(const std::string &url) const {
        return {zeusThreeLoadAsync(url.c_str()), [](WebPromise p) -> zeus::Result<GLTF> {
                    auto id = webPromiseTakeThreeModel(p);
                    if (!id)
                        return std::unexpected(WEB_INVALID);
                    GLTF gltf{Import{}.scene(id)};
                    auto count = zeusThreeClipCount(id);
                    for (uint32_t i = 0; i < count; i++) {
                        size_t n = zeusThreeClipName(id, i, nullptr, 0);
                        if (!n)
                            return std::unexpected(WEB_INVALID);
                        std::string name(n - 1, ' ');
                        zeusThreeClipName(id, i, name.data(), n);
                        gltf.animations.push_back({std::move(name), i});
                    }
                    return gltf;
                }};
    }
};
class AnimationAction {
    Ref<Object3D> root;
    uint32_t index;
    AnimationAction &command(uint32_t op, double value = 0, uint32_t other = 0) {
        root->animate(op, index, other, value);
        return *this;
    }

  public:
    AnimationAction(Ref<Object3D> model, uint32_t i) : root(model), index(i) {}
    AnimationAction &play() { return command(ZEUS_THREE_PLAY); }
    AnimationAction &stop() { return command(ZEUS_THREE_STOP); }
    AnimationAction &reset() { return command(ZEUS_THREE_RESET); }
    AnimationAction &setPaused(bool paused) { return command(ZEUS_THREE_PAUSE, paused); }
    AnimationAction &setEffectiveTimeScale(double value) { return command(ZEUS_THREE_TIME_SCALE, value); }
    AnimationAction &setEffectiveWeight(double value) { return command(ZEUS_THREE_WEIGHT, value); }
    AnimationAction &setLoop(uint32_t mode, double repetitions = -1) {
        return command(ZEUS_THREE_LOOP, repetitions, mode);
    }
    AnimationAction &crossFadeFrom(AnimationAction &previous, double duration) {
        if (root == previous.root)
            command(ZEUS_THREE_CROSS_FADE, duration, previous.index);
        return *this;
    }
    AnimationAction &crossFadeTo(AnimationAction &next, double duration) {
        next.crossFadeFrom(*this, duration);
        return *this;
    }
};
class AnimationMixer {
    Ref<Object3D> root;
    std::map<uint32_t, AnimationAction> actions;

  public:
    explicit AnimationMixer(Ref<Object3D> model) : root(model) {}
    AnimationAction &clipAction(const AnimationClip &clip) {
        return actions.try_emplace(clip.index, root, clip.index).first->second;
    }
    AnimationMixer &update(double dt) {
        root->animate(ZEUS_THREE_UPDATE, 0, 0, dt);
        return *this;
    }
    AnimationMixer &setTime(double t) {
        root->animate(ZEUS_THREE_SET_TIME, 0, 0, t);
        return *this;
    }
    AnimationMixer &stopAllAction() {
        root->animate(ZEUS_THREE_STOP_ALL, 0, 0, 0);
        return *this;
    }
};
struct RenderTarget {
    Ref<Texture> texture;
};
class WebGPURenderer {
    zeus::Handle<ZeusThreeRenderer, zeusThreeDispose> handle;
    Ref<RenderTarget> target;
    std::vector<ZeusThreeProperties> batch, lights;
    std::vector<ZeusThree> targets;
    struct Loop {
        Ref<std::function<void(double)>> fn;
        uint32_t frame{};
    };
    static Loop &loop() {
        static Loop state;
        return state;
    }
    static void tick(double t) {
        auto &state = loop();
        state.frame = 0;
        if (auto next = state.fn)
            (*next)(t);
        if (state.fn && !state.frame)
            state.frame = requestAnimationFrame(tick);
    }
    bool sync(Scene &scene, Camera &camera) {
        batch.clear();
        lights.clear();
        targets.clear();
        scene.traverse([&](Object3D &o) {
            batch.push_back(o.properties());
            if (auto *target = o.lightTarget()) {
                lights.push_back(batch.back());
                targets.push_back(target->id);
            }
        });
        if (shadowMap.enabled)
            batch.front().flags |= ZEUS_THREE_SHADOWS;
        // The camera and a light's default target can live outside the scene.
        // Include their ancestry once, then resolve all light targets together.
        std::map<ZeusThree, bool> extra;
        auto include = [&](Object3D *o) {
            auto *root = o;
            while (root && root != &scene)
                root = root->parent;
            if (root == &scene)
                return;
            while (o && extra.emplace(o->id, true).second) {
                batch.push_back(o->properties());
                o = o->parent;
            }
        };
        include(&camera);
        if (!targets.empty())
            scene.traverse([&](Object3D &o) {
                if (auto *t = o.lightTarget())
                    include(t);
            });
        return zeusThreeUpdate(batch.data(), batch.size()) &&
               zeusThreeUpdateTargets(lights.data(), targets.data(), targets.size());
    }

  public:
    struct {
        bool enabled{};
    } shadowMap;
    bool autoClear{true};
    zeus::Future<void> init() {
        if (!handle) {
            auto result = co_await zeus::Future<ZeusThreeRenderer>{
                zeusThreeInit(),
                [](WebPromise p) -> zeus::Result<ZeusThreeRenderer> { return webPromiseTakeThreeRenderer(p); }};
            if (!result)
                co_return std::unexpected(result.error());
            if (!*result)
                co_return std::unexpected(WEB_REFUSED);
            handle = decltype(handle)(*result);
        }
        co_return zeus::Result<void>{};
    }
    ZeusThreeRenderer get() const { return handle.get(); }
    Ref<RenderTarget> createRenderTarget(unsigned width, unsigned height) {
        auto t = zeusThreeRenderTarget(get(), width, height);
        return t ? make<RenderTarget>(make<Texture>(t)) : nullptr;
    }
    void setRenderTarget(Ref<RenderTarget> t) { target = std::move(t); }
    Ref<RenderTarget> getRenderTarget() const { return target; }
    bool render(Scene &scene, Camera &camera) {
        return sync(scene, camera) &&
               zeusThreeRender(get(), scene.id, camera.id, target ? raw(target->texture) : nullptr, !autoClear);
    }
    bool encode(Scene &scene, Camera &camera, WGPUCommandEncoder encoder, WGPUTexture texture, bool load = false) {
        return sync(scene, camera) && zeusThreeEncode(scene.id, camera.id, encoder, texture, load);
    }
    void setAnimationLoop(std::function<void(double)> callback) {
        auto &state = loop();
        if (state.frame)
            cancelAnimationFrame(state.frame);
        state.fn = callback ? make<std::function<void(double)>>(std::move(callback)) : nullptr;
        state.frame = state.fn ? requestAnimationFrame(tick) : 0;
    }
    void dispose() {
        setAnimationLoop(nullptr);
        target.reset();
        handle = {};
    }
};
struct TextureLoader {
    WebGPURenderer &renderer;
    zeus::Future<Ref<Texture>> loadAsync(const std::string &url) const {
        return {zeusThreeTextureAsync(renderer.get(), url.c_str()), [](WebPromise p) -> zeus::Result<Ref<Texture>> {
                    auto t = webPromiseTakeThreeTexture(p);
                    if (!t)
                        return std::unexpected(WEB_INVALID);
                    return make<Texture>(t);
                }};
    }
};
} // namespace THREE
