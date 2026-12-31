// Both dimensions use the console's native Rapier service. A World owns
// a single command buffer. No handle or scratch pointer crosses worlds.
export function rapier(dimension) {
    if (dimension !== 2 && dimension !== 3) throw new RangeError("Choose 2D or 3D");
    const { World: Device, op, kind, flag, status } = Zeus.physics;
    const flat = dimension === 2;
    const axes = flat ? ["x","y"] : ["x","y","z"];
    const zero = flat ? [0,0] : [0,0,0];
    const identity = flat ? [0] : [0,0,0,1];
    function scalar(value, min=-1e12, max=1e12) {
        if (!Number.isFinite(value) || value < min || value > max)
            throw new RangeError("Invalid Rapier value " + value);
        return value;
    }
    function vector(v) { return axes.map(k => scalar(v[k])); }
    function coords(values) {
        if (values.length !== dimension) throw new TypeError("Expected " + dimension + " coordinates");
        return values.map(x => scalar(x));
    }
    function xyz(v) { return flat ? {x:v[0], y:v[1]} : {x:v[0], y:v[1], z:v[2]}; }
    function quaternion(r) {
        if (flat) return [scalar(r)];
        const q = [...vector(r),scalar(r.w)];
        const n = Math.hypot(...q);
        if (!n) throw new RangeError("Zero quaternion");
        return q.map(x => x/n);
    }
    function rotation(q) { return flat ? q[0] : {...xyz(q), w:q[3]}; }
    function angular(w) { return flat ? [scalar(w)] : vector(w); }
    function positive(x) { return scalar(x, 1e-12); }
    function bit(flags, mask, on) { return on ? flags | mask : flags & ~mask; }

    class Desc {
        p = zero;
        q = identity;
        flags = 0;
        constructor(type) { this.kind = type; }
        setTranslation(...values) { this.p = coords(values); return this; }
        setRotation(r) { this.q = quaternion(r); return this; }
    }

    class RigidBodyDesc extends Desc {
        static dynamic() { return new RigidBodyDesc(kind.DYNAMIC); }
        static fixed() { return new RigidBodyDesc(kind.FIXED); }
        static kinematicPositionBased() { return new RigidBodyDesc(kind.POSITION); }
        static kinematicVelocityBased() { return new RigidBodyDesc(kind.VELOCITY); }
        v = zero;
        w = flat ? [0] : zero;
        params = [0,0,0,1];
        setLinvel(...values) { this.v = coords(values); return this; }
        setAngvel(w) { this.w = angular(w); return this; }
        setLinearDamping(x) { this.params[0] = scalar(x,0); return this; }
        setAngularDamping(x) { this.params[1] = scalar(x,0); return this; }
        setAdditionalMass(x) { this.params[2] = scalar(x,0); return this; }
        setGravityScale(x) { this.params[3] = scalar(x); return this; }
        setCcdEnabled(on) { this.flags = bit(this.flags,flag.CCD,on); return this; }
        setSleeping(on) { this.flags = bit(this.flags,flag.SLEEPING,on); return this; }
        setCanSleep(on) { this.flags = bit(this.flags,flag.NO_SLEEP,!on); return this; }
        lockRotations() { this.flags |= flag.LOCK_ROTATION; return this; }
    }

    const ActiveEvents = Object.freeze({NONE:0, COLLISION_EVENTS:1, CONTACT_FORCE_EVENTS:2});
    class ColliderDesc extends Desc {
        constructor(type, sizes=[], data, b=0) {
            super(type);
            this.params = [0,0,0,0.5,0,1,0];
            sizes.forEach((n,i) => this.params[i] = positive(n));
            this.data = data;
            this.b = b;
        }
        static ball(radius) { return new ColliderDesc(kind.BALL,[radius]); }
        static cuboid(...halfExtents) { return new ColliderDesc(kind.BOX,coords(halfExtents)); }
        static capsule(halfHeight,radius) { return new ColliderDesc(kind.CAPSULE,[halfHeight,radius]); }
        static convexHull(vertices) { return new ColliderDesc(kind.HULL,[],Float32Array.from(vertices)); }
        static polyline(vertices) { return new ColliderDesc(kind.LINE,[],Float32Array.from(vertices)); }
        static trimesh(vertices,indices) {
            const count = vertices.length / dimension;
            if (!Number.isInteger(count) || indices.length%3 ||
                indices.some(i => !Number.isInteger(i) || i < 0 || i >= count))
                throw new RangeError("Invalid Rapier mesh");
            const data = new Float32Array(vertices.length+indices.length);
            data.set(vertices);
            data.set(indices,vertices.length);
            return new ColliderDesc(kind.MESH,[],data,count);
        }
        static halfspace(normal) {
            const d=new ColliderDesc(kind.HALFSPACE);
            d.v=vector(normal); return d;
        }
        static heightfield(heights,scale,rows=0) {
            return new ColliderDesc(kind.HEIGHTFIELD,vector(scale),Float32Array.from(heights),rows);
        }
        static voxels(cellSize,points) {
            return new ColliderDesc(kind.VOXELS,vector(cellSize),Float32Array.from(points));
        }
        static compound(children) {
            const data=new Float32Array(children.length*12);
            children.forEach((c,i)=>{
                if (!(c instanceof ColliderDesc)||c.kind<1||c.kind>5)
                    throw new TypeError("Expected a primitive shape");
                data[12*i]=c.kind; data.set(c.p,12*i+1); data.set(c.q,12*i+5);
                data.set(c.params.slice(0,3),12*i+9);
            });
            return new ColliderDesc(kind.COMPOUND,[],data);
        }
        setActiveHooks(on) { this.flags=bit(this.flags,flag.HOOKS,on); return this; }
        setFriction(x) { this.params[3] = scalar(x,0); return this; }
        setRestitution(x) { this.params[4] = scalar(x,0); return this; }
        setDensity(x) { this.params[5] = positive(x); return this; }
        setContactForceEventThreshold(x) { this.params[6] = scalar(x,0); return this; }
        setSensor(on) { this.flags = bit(this.flags,flag.SENSOR,on); return this; }
        setActiveEvents(events) {
            this.flags = bit(this.flags,flag.EVENTS,events & ActiveEvents.COLLISION_EVENTS);
            this.flags = bit(this.flags,flag.FORCES,events & ActiveEvents.CONTACT_FORCE_EVENTS);
            return this;
        }
    }
    if (!flat) {
        ColliderDesc.cylinder = (halfHeight,radius) => new ColliderDesc(kind.CYLINDER,[halfHeight,radius]);
        ColliderDesc.cone = (halfHeight,radius) => new ColliderDesc(kind.CONE,[halfHeight,radius]);
    }

    class Handle {
        constructor(world,id) {
            this.world = world;
            this.handle = id;
        }
        isValid() { return this.world._objects.get(this.handle) === this; }
        _send(command) {
            this.world._check(this);
            this.world._enqueue({...command,id:this.handle});
        }
    }
    class RigidBody extends Handle {
        constructor(world,id,desc) {
            super(world,id);
            this._type = desc.kind;
            this._colliders = new Set();
            this._sync({position:desc.p, rotation:desc.q, velocity:desc.v, angularVelocity:desc.w, flags:desc.flags});
        }
        _sync(state) {
            this._state = state;
            this._nextP = state.position;
            this._nextQ = state.rotation;
        }
        isDynamic() { return this._type === kind.DYNAMIC; }
        isFixed() { return this._type === kind.FIXED; }
        isKinematic() { return !this.isDynamic() && !this.isFixed(); }
        isSleeping() { return !!(this._state.flags & flag.SLEEPING); }
        numColliders() { return this._colliders.size; }
        collider(i) { return [...this._colliders][i]; }
        translation() { return xyz(this._state.position); }
        rotation() { return rotation(this._state.rotation); }
        linvel() { return xyz(this._state.velocity); }
        angvel() { const w = this._state.angularVelocity; return flat ? w[0] : xyz(w); }
        setTranslation(p,wake=true) { this._send({op:op.POSE,a:1,b:+!wake,p:vector(p)}); }
        setRotation(q,wake=true) { this._send({op:op.POSE,a:2,b:+!wake,q:quaternion(q)}); }
        setLinvel(v,wake=true) { this._send({op:op.VELOCITY,a:1,b:+!wake,v:vector(v)}); }
        setAngvel(w,wake=true) { this._send({op:op.VELOCITY,a:2,b:+!wake,w:angular(w)}); }
        setNextKinematicTranslation(t) {
            const p = vector(t);
            this._send({op:op.KINEMATIC,p,q:this._nextQ});
            this._nextP = p;
        }
        setNextKinematicRotation(r) {
            const q = quaternion(r);
            this._send({op:op.KINEMATIC,p:this._nextP,q});
            this._nextQ = q;
        }
        applyImpulse(v,wake=true) { this._send({op:op.IMPULSE,v:vector(v),b:+!wake}); }
        addForce(v,wake=true) { this._send({op:op.FORCE,v:vector(v),b:+!wake}); }
        applyImpulseAtPoint(v,p,wake=true) {
            this._send({op:op.IMPULSE,flags:flag.AT_POINT,v:vector(v),p:vector(p),b:+!wake});
        }
        addForceAtPoint(v,p,wake=true) {
            this._send({op:op.FORCE,flags:flag.AT_POINT,v:vector(v),p:vector(p),b:+!wake});
        }
        applyTorqueImpulse(w) { this._send({op:op.TORQUE,w:angular(w),a:1}); }
        addTorque(w) { this._send({op:op.TORQUE,w:angular(w)}); }
        setFlags({ccd=false,lockRotation=false,gravityScale=1}) {
            this._send({op:op.SET_FLAGS,flags:(ccd?flag.CCD:0)|(lockRotation?flag.LOCK_ROTATION:0),
                params:[scalar(gravityScale)]});
        }
        resetForces() { this._send({op:op.RESET}); }
        sleep() { this._send({op:op.SLEEP,a:1}); }
        wakeUp() { this._send({op:op.SLEEP}); }
    }

    class Collider extends Handle {
        constructor(world,id,desc,parent) {
            super(world,id);
            this._parent = parent;
            this._material = [desc.params[3],desc.params[4]];
            this._flags = desc.flags;
        }
        parent() { return this._parent; }
        friction() { return this._material[0]; }
        restitution() { return this._material[1]; }
        isSensor() { return !!(this._flags & flag.SENSOR); }
        _change(params,flags) {
            this._send({op:op.MATERIAL,params,flags});
            this._material = params;
            this._flags = flags;
        }
        setFriction(x) { this._change([scalar(x,0),this.restitution()],this._flags); }
        setRestitution(x) { this._change([this.friction(),scalar(x,0)],this._flags); }
        setSensor(on) { this._change(this._material,bit(this._flags,flag.SENSOR,on)); }
        setCollisionGroups(groups) { this._send({op:op.GROUPS,a:groups>>>16,b:groups&65535}); }
    }

    class Ray {
        constructor(origin,dir) {
            this.origin = xyz(vector(origin));
            this.dir = xyz(vector(dir));
        }
        pointAt(t) {
            const v = vector(this.dir);
            return xyz(vector(this.origin).map((p,i) => p + v[i]*t));
        }
    }
    class EventQueue {
        constructor(autoDrain=true) { this.autoDrain = autoDrain; this.clear(); }
        clear() { this._collisions = []; this._forces = []; }
        free() { this.clear(); }
        _push(events,dt) {
            if (this.autoDrain) this.clear();
            for (const e of events) {
                if (e.kind === kind.FORCE) {
                    // Rapier records the impulse vector and the force magnitude.
                    e.force = xyz(e.value.map(n => n/dt));
                    this._forces.push(e);
                }
                if (e.kind === kind.START || e.kind === kind.STOP) this._collisions.push(e);
            }
        }
        drainCollisionEvents(fn) {
            for (const e of this._collisions.splice(0)) fn(e.a,e.b,e.kind === kind.START);
        }
        drainContactForceEvents(fn) {
            for (const e of this._forces.splice(0)) fn({
                collider1: () => e.a, collider2: () => e.b,
                totalForce: () => e.force, totalForceMagnitude: () => e.value[3],
            });
        }
    }

    class World {
        _objects = new Map();
        _commands = [];
        _next = 1;
        _bodyCount = 0;
        _floats = 0;
        _busy = false;
        tick = 0;
        lostEvents = 0;
        timestep = 1/60;
        constructor(gravity,device) {
            this.gravity = xyz(vector(gravity));
            this._device = device ?? new Device(dimension);
            this.hz = 0;
        }
        _ready() {
            if (!this._device.id) throw new Error("Freed Rapier world");
            if (this._busy) throw new Error("Await the pending Rapier operation before changing the world");
        }
        _check(obj,type=Handle) {
            if (!(obj instanceof type) || this._objects.get(obj.handle) !== obj)
                throw new TypeError("Removed object or wrong Rapier world");
        }
        _enqueue(command) {
            this._ready();
            if (this._commands.length >= 4094) throw new RangeError("Rapier batch full, await world.flush()");
            this._commands.push(command);
        }
        _insert(obj,command) {
            this._enqueue({...command,id:obj.handle});
            obj._op=command.op;
            this._objects.set(obj.handle,obj);
            ++this._next;
            return obj;
        }
        createRigidBody(desc) {
            if (!(desc instanceof RigidBodyDesc)) throw new TypeError("Expected a RigidBodyDesc");
            const body = this._insert(new RigidBody(this,this._next,desc),
                {...desc,op:op.BODY,a:1,params:desc.params.slice()});
            ++this._bodyCount;
            return body;
        }
        createCollider(desc,parent=null) {
            if(desc instanceof Handle) {
                this._check(desc);
                if(desc._op!==op.SHAPE) throw new TypeError("Expected reusable shape");
                desc = new ColliderDesc(0,[],undefined,desc.handle);
            }
            if (!(desc instanceof ColliderDesc)) throw new TypeError("Expected a ColliderDesc");
            if (parent) this._check(parent,RigidBody);
            const len = desc.data?.length ?? 0;
            if (this._floats+len > 1048576) throw new RangeError("Rapier geometry buffer full");
            const collider = this._insert(new Collider(this,this._next,desc,parent),
                {...desc,op:op.COLLIDER,a:parent?.handle,params:desc.params.slice(),offset:this._floats,len});
            this._floats += len;
            parent?._colliders.add(collider);
            return collider;
        }
        getRigidBody(id) {
            const obj = this._objects.get(id);
            return obj instanceof RigidBody ? obj : null;
        }
        getCollider(id) {
            const obj = this._objects.get(id);
            return obj instanceof Collider ? obj : null;
        }
        removeRigidBody(body) {
            this._check(body,RigidBody);
            this._enqueue({op:op.REMOVE,id:body.handle});
            for (const collider of body._colliders) this._objects.delete(collider.handle);
            body._colliders.clear();
            this._objects.delete(body.handle);
            for(const obj of this._objects.values()) {
                if(obj._bodies?.includes(body.handle))this._objects.delete(obj.handle);
            }
            --this._bodyCount;
        }
        removeCollider(collider) {
            this._check(collider,Collider);
            this._enqueue({op:op.REMOVE,id:collider.handle});
            collider.parent()?._colliders.delete(collider);
            this._objects.delete(collider.handle);
        }
        getObject(id) { return this._objects.get(id) ?? null; }
        remove(obj) {
            if(obj instanceof RigidBody) return this.removeRigidBody(obj);
            if(obj instanceof Collider) return this.removeCollider(obj);
            this._check(obj);
            obj._send({op:op.REMOVE});
            this._objects.delete(obj.handle);
        }
        _id(obj,type=Handle) {
            this._check(obj,type);
            return obj.handle;
        }
        _create(cmd,bodies=[]) {
            const obj=new Handle(this,this._next);
            obj._bodies=bodies;
            return this._insert(obj,cmd);
        }
        createShape(desc) {
            if(!(desc instanceof ColliderDesc))throw new TypeError("Expected ColliderDesc");
            const len=desc.data?.length ?? 0;
            if(this._floats+len>1048576)throw new RangeError("Geometry buffer full");
            const obj=this._create({...desc,op:op.SHAPE,offset:this._floats,len,params:desc.params.slice()});
            this._floats+=len;
            return obj;
        }
        createJoint(type,body1,body2,options={}) {
            const a=this._id(body1,RigidBody),b=this._id(body2,RigidBody);
            const {anchor1,anchor2,axis,limits,multibody,length,stiffness,damping}=options;
            return this._create({op:op.JOINT,kind:type,a,b,p:anchor1&&vector(anchor1),
                q:anchor2&&vector(anchor2),v:axis&&vector(axis),
                flags:(multibody?flag.MULTIBODY:0)|(limits?flag.LIMITS:0),
                params:limits??[length,stiffness,damping]},[a,b]);
        }
        setMotor(joint,position,velocity,stiffness,damping,maxForce=0,linear=false) {
            this._enqueue({op:op.MOTOR,id:this._id(joint),a:+linear,
                params:[position,velocity,stiffness,damping,maxForce]});
        }
        setLimits(joint,min,max,linear=false) {
            this._enqueue({op:op.LIMITS,id:this._id(joint),a:+linear,params:[min,max]});
        }
        solveIK(joint,position,rotation) {
            this._enqueue({op:op.IK,id:this._id(joint),p:vector(position),q:quaternion(rotation)});
        }
        tune(iterations,ccdSubsteps,lengthUnit=0) {
            this._enqueue({op:op.TUNE,a:iterations,b:ccdSubsteps,params:[lengthUnit]});
        }
        setDebug(enabled) { this._enqueue({op:op.DEBUG,a:+enabled}); }
        debugRender(room) { return this._device.lines(room); }
        read(room=this._bodyCount) { return this._device.read(room); }
        events(room) { return this._device.events(room); }
        particles(room) { return this._device.particles(room); }
        createCharacterController(offset=0,up) {
            return this._create({op:op.CHARACTER,params:[offset],v:up&&vector(up)});
        }
        async moveCharacter(controller,shape,position,rotation,delta,exclude) {
            const r=await this._query({op:op.MOVE,id:this._id(controller),b:this._id(shape),
                a:exclude&&this._id(exclude,RigidBody),p:vector(position),q:quaternion(rotation),v:vector(delta)});
            return {translation:xyz(r.v),grounded:!!r.a,collisions:r.b};
        }
        createPidController(kp,ki,kd) {
            return this._create({op:op.PID,params:[kp,ki,kd],flags:ki===0?flag.PD:0});
        }
        async correct(controller,body,position,rotation,velocity,angularVelocity) {
            const r=await this._run(0,null,{op:op.CORRECT,id:this._id(controller),a:this._id(body,RigidBody),
                p:vector(position),q:quaternion(rotation),v:velocity&&vector(velocity),
                w:angularVelocity===undefined?zero:angular(angularVelocity)});
            return {linvel:xyz(r.v),angvel:flat?r.w[0]:xyz(r.w)};
        }
        createVehicleController(body) {
            if(flat)throw new TypeError("Vehicles require 3D");
            const a=this._id(body,RigidBody);
            return this._create({op:op.VEHICLE,a},[a]);
        }
        async addWheel(vehicle,point,direction,axle,rest,radius,stiffness=0) {
            const r=await this._run(0,null,{op:op.WHEEL,id:this._id(vehicle),p:vector(point),
                v:vector(direction),w:vector(axle),params:[rest,radius,stiffness]});
            return r.a;
        }
        drive(vehicle,index,force,steering,brake) {
            this._enqueue({op:op.DRIVE,id:this._id(vehicle),a:index,params:[force,steering,brake]});
        }
        async wheelState(vehicle,index) {
            const r=await this._run(0,null,{op:op.WHEEL_STATE,id:this._id(vehicle),a:index});
            return {center:xyz(r.p),rotation:r.p[3],speed:r.v[3],inContact:!!r.a};
        }
        createSoftBody(type,{origin,span,span2,columns,rows,layers,tearStrain,tearForce,fem,stream=true}) {
            return this._create({op:op.SOFT,kind:type,p:vector(origin),v:vector(span),w:span2&&vector(span2),
                a:columns,b:rows,params:[tearStrain,tearForce,layers],flags:(fem?flag.FEM:0)|(stream?flag.STREAM:0)});
        }
        pinParticle(soft,index,pinned=true) {
            this._enqueue({op:op.PIN,id:this._id(soft),a:index,b:+pinned});
        }
        attachParticle(soft,index,body) {
            this._enqueue({op:op.ATTACH,id:this._id(soft),a:index,b:this._id(body,RigidBody)});
        }
        setParticleTarget(soft,index,position) {
            this._enqueue({op:op.SOFT_TARGET,id:this._id(soft),a:index,p:vector(position)});
        }
        applyParticleImpulse(soft,index,impulse) {
            this._enqueue({op:op.SOFT_IMPULSE,id:this._id(soft),a:index,v:vector(impulse)});
        }
        tear(soft,edge) { this._enqueue({op:op.TEAR,id:this._id(soft),a:edge}); }
        cut(soft,a,b,c) {
            this._enqueue({op:op.CUT,id:this._id(soft),p:vector(a),v:vector(b),w:flat?zero:vector(c)});
        }
        async volume(soft,factor=0) {
            return (await this._run(0,null,{op:op.VOLUME,id:this._id(soft),params:[factor]})).p[0];
        }
        async particle(soft,index) {
            const r=await this._run(0,null,{op:op.PARTICLE,id:this._id(soft),a:index});
            return {position:xyz(r.p),velocity:xyz(r.v),count:r.a};
        }
        _sync() {
            const state=this.read();
            if(state.error)throw Error("Rapier simulation failed with status "+state.error);
            for(const s of state.bodies)this.getRigidBody(s.id)?._sync(s);
            this.tick=state.tick;
            this.lostEvents=state.lostEvents;
            this.hz=state.hz;
            return state;
        }
        async _run(steps,queue,query,detect=false) {
            this._ready();
            if(queue && !(queue instanceof EventQueue))throw new TypeError("Expected an EventQueue");
            if(this.hz && steps)throw new Error("Pause before manual stepping");
            const commands=[{op:op.GRAVITY,p:vector(this.gravity)}];
            if(!this.hz)commands.push({op:op.TIMESTEP,params:[scalar(this.timestep,1e-6,1)]});
            commands.push(...this._commands);
            if(detect)commands.push({op:op.DETECT});
            if(query)commands.push(query);
            if(commands.length>4096)throw new RangeError("Flush pending edits before querying this batch");
            const data=new Float32Array(this._floats);
            for(const c of commands)if(c.len)data.set(c.data,c.offset);
            this._busy=true;
            try {
                const results=await this._device.submit(commands,steps,data);
                for(const [i,r] of results.entries()) {
                    if(r.status && !(commands[i]===query && r.status===status.NOT_FOUND))
                        throw Error("Rapier op "+commands[i].op+" failed with status "+r.status);
                }
                this._commands=[];
                this._floats=0;
                this._sync();
                if(queue)queue._push(this._device.events(),this.timestep);
                return results.at(-1);
            } catch(e) {
                // Commands can succeed individually. Never replay partial edits.
                this._close();
                throw e;
            } finally {this._busy=false;}
        }
        async step(queue,count=1) {await this._run(count,queue);}
        async flush() {await this._run(0);}
        async run(hz=60) {
            if(!Number.isInteger(hz)||hz<1||hz>1000)throw new RangeError("Expected 1 to 1000 Hz");
            await this._run(0,null,{op:op.RUN,a:hz});
            this.timestep=1/hz;
            this._device.onFrame(()=>{
                if(this._busy)return;
                try {
                    const sample=this.read(0);
                    if(sample.error || sample.tick!==this.tick)this._sync();
                }
                catch(error) {this.error=error;this._device.onFrame(null);}
            });
        }
        async pause() {
            await this._run(0,null,{op:op.PAUSE});
            this._device.onFrame(null);
        }
        async setContactHook(path) {
            this._ready();
            this._busy=true;
            try {await this._device.setContactHook(path);}
            finally {this._busy=false;}
        }
        async detect() {await this._run(0,null,{op:op.DETECT});}
        _query(query) {return this._run(0,null,query,true);}
        async contactPair(first,second) {
            const r=await this._query({op:op.CONTACT,a:this._id(first,Collider),b:this._id(second,Collider)});
            return {active:!!r.a,impulse:xyz(r.v)};
        }
        async _hit(query,{exclude,excludeSensors}={}) {
            const r=await this._query({...query,a:exclude&&this._id(exclude,RigidBody),
                flags:excludeSensors?flag.EXCLUDE_SENSORS:0});
            if(r.status===status.NOT_FOUND)return null;
            return {collider:this.getCollider(r.id),point:xyz(r.p),timeOfImpact:r.p[3],normal:xyz(r.v),inside:!!r.b};
        }
        castRayAndGetNormal(ray,maxToi,solid=true,filter) {
            if(!solid)throw new RangeError("Only solid ray casts are supported");
            return this._hit({op:op.RAY,p:vector(ray.origin),v:vector(ray.dir),params:[positive(maxToi)]},filter);
        }
        castRay(ray,maxToi,solid=true,filter) {return this.castRayAndGetNormal(ray,maxToi,solid,filter);}
        projectPoint(point,maxDistance,filter) {
            return this._hit({op:op.PROJECT,p:vector(point),params:[positive(maxDistance)]},filter);
        }
        castShape(shape,p,q,v,maxToi,filter) {
            return this._hit({op:op.SHAPE_CAST,b:this._id(shape),p:vector(p),q:quaternion(q),
                v:vector(v),params:[positive(maxToi)]},filter);
        }
        intersectionWithShape(shape,p,q,filter) {
            return this._hit({op:op.INTERSECT,b:this._id(shape),p:vector(p),q:quaternion(q)},filter);
        }
        intersectionWithAabb(min,max,filter) {
            return this._hit({op:op.AABB,p:vector(min),v:vector(max)},filter);
        }
        async snapshot() {
            await this.flush();
            this._ready();
            this._busy=true;
            try {
                const saved=await this._device.snapshot();
                // The solver owns the state. Only the information required to
                // reconstruct the JS handles is retained on this side.
                const gravity={...this.gravity}, dt=this.timestep, next=this._next;
                const objects=Array.from(this._objects.values(),o=>({
                    id:o.handle,op:o._op,type:o._type,parent:o._parent?.handle,
                    flags:o._flags,material:o._material?.slice(),bodies:o._bodies
                }));
                return {free:()=>saved.free(),restore:async()=>{
                    const w=new World(gravity,saved.restore());
                    w._next=next;
                    w.timestep=dt;
                    for(const o of objects) {
                        let obj;
                        if(o.op===op.BODY) {
                            obj=new RigidBody(w,o.id,new RigidBodyDesc(o.type));
                            ++w._bodyCount;
                        } else if(o.op===op.COLLIDER) {
                            const parent=w.getRigidBody(o.parent);
                            obj=new Collider(w,o.id,{flags:o.flags,params:[0,0,0,...o.material]},parent);
                            parent?._colliders.add(obj);
                        } else {
                            obj=new Handle(w,o.id);
                            obj._bodies=o.bodies;
                        }
                        obj._op=o.op;
                        w._objects.set(o.id,obj);
                    }
                    await w.flush();
                    return w;
                }};
            }finally{this._busy=false;}
        }
        _close() {
            this._device.close();
            this._objects.clear();
            this._commands=[];
        }
        free() {if(this._device.id){this._ready();this._close();}}
    }
    return {World,RigidBodyDesc,RigidBody,ColliderDesc,Collider,Ray,EventQueue,ActiveEvents,op,kind,flag,status};
}
